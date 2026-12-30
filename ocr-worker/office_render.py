"""Render Office files with an installed local engine, using disposable copies.

Uses direct Win32 ctypes COM Automation (IDispatch) + Win32 JobObject isolation in a
lightweight warm helper subprocess — eliminating PowerShell startup and C# compilation
(Add-Type / csc.exe) on every preview while preserving strict process isolation, macro
disabling, external-resource blocking, and zero source writes.
"""
import atexit
from collections import OrderedDict
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import queue
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import zipfile
import xml.etree.ElementTree as ET


class RenderUnavailable(Exception):
    pass


# ---- Win32 JobObject + Process Snapshot + Pure-ctypes IDispatch COM ----

if os.name == "nt":
    _kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    _user32 = ctypes.WinDLL("user32", use_last_error=True)
    _ole32 = ctypes.WinDLL("ole32")
    _oleaut32 = ctypes.WinDLL("oleaut32")

    class _GUID(ctypes.Structure):
        _fields_ = [
            ("Data1", wintypes.DWORD),
            ("Data2", wintypes.WORD),
            ("Data3", wintypes.WORD),
            ("Data4", ctypes.c_ubyte * 8),
        ]

    _IID_NULL = _GUID(0, 0, 0, (ctypes.c_ubyte * 8)(0, 0, 0, 0, 0, 0, 0, 0))
    _IID_IDISPATCH = _GUID(
        0x00020400, 0x0000, 0x0000,
        (ctypes.c_ubyte * 8)(0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46),
    )

    class _JOBOBJECT_BASIC_LIMIT_INFORMATION(ctypes.Structure):
        _fields_ = [
            ("PerProcessUserTimeLimit", ctypes.c_int64),
            ("PerJobUserTimeLimit", ctypes.c_int64),
            ("LimitFlags", wintypes.DWORD),
            ("MinimumWorkingSetSize", ctypes.c_size_t),
            ("MaximumWorkingSetSize", ctypes.c_size_t),
            ("ActiveProcessLimit", wintypes.DWORD),
            ("Affinity", ctypes.c_size_t),
            ("PriorityClass", wintypes.DWORD),
            ("SchedulingClass", wintypes.DWORD),
        ]

    class _IO_COUNTERS(ctypes.Structure):
        _fields_ = [(name, ctypes.c_uint64) for name in (
            "ReadOperationCount", "WriteOperationCount", "OtherOperationCount",
            "ReadTransferCount", "WriteTransferCount", "OtherTransferCount",
        )]

    class _JOBOBJECT_EXTENDED_LIMIT_INFORMATION(ctypes.Structure):
        _fields_ = [
            ("BasicLimitInformation", _JOBOBJECT_BASIC_LIMIT_INFORMATION),
            ("IoInfo", _IO_COUNTERS),
            ("ProcessMemoryLimit", ctypes.c_size_t),
            ("JobMemoryLimit", ctypes.c_size_t),
            ("PeakProcessMemoryUsed", ctypes.c_size_t),
            ("PeakJobMemoryUsed", ctypes.c_size_t),
        ]

    class _PROCESSENTRY32W(ctypes.Structure):
        _fields_ = [
            ("dwSize", wintypes.DWORD),
            ("cntUsage", wintypes.DWORD),
            ("th32ProcessID", wintypes.DWORD),
            ("th32DefaultHeapID", ctypes.c_size_t),
            ("th32ModuleID", wintypes.DWORD),
            ("cntThreads", wintypes.DWORD),
            ("th32ParentProcessID", wintypes.DWORD),
            ("pcPriClassBase", wintypes.LONG),
            ("dwFlags", wintypes.DWORD),
            ("szExeFile", wintypes.WCHAR * 260),
        ]

    class _VARIANT_UNION(ctypes.Union):
        _fields_ = [
            ("llVal", ctypes.c_int64),
            ("lVal", ctypes.c_int32),
            ("boolVal", ctypes.c_int16),
            ("scode", ctypes.c_int32),
            ("bstrVal", ctypes.c_void_p),
            ("pdispVal", ctypes.c_void_p),
            ("dblVal", ctypes.c_double),
            ("raw", ctypes.c_byte * 16),
        ]

    class _VARIANT(ctypes.Structure):
        _fields_ = [
            ("vt", ctypes.c_uint16),
            ("wReserved1", ctypes.c_uint16),
            ("wReserved2", ctypes.c_uint16),
            ("wReserved3", ctypes.c_uint16),
            ("u", _VARIANT_UNION),
        ]

    class _DISPPARAMS(ctypes.Structure):
        _fields_ = [
            ("rgvarg", ctypes.POINTER(_VARIANT)),
            ("rgdispidNamedArgs", ctypes.POINTER(ctypes.c_int32)),
            ("cArgs", ctypes.c_uint32),
            ("cNamedArgs", ctypes.c_uint32),
        ]

    class _EXCEPINFO(ctypes.Structure):
        _fields_ = [
            ("wCode", ctypes.c_uint16),
            ("wReserved", ctypes.c_uint16),
            ("bstrSource", ctypes.c_void_p),
            ("bstrDescription", ctypes.c_void_p),
            ("bstrHelpFile", ctypes.c_void_p),
            ("dwHelpContext", ctypes.c_uint32),
            ("pvReserved", ctypes.c_void_p),
            ("pfnDeferredFillIn", ctypes.c_void_p),
            ("scode", ctypes.c_int32),
        ]

    _VT_EMPTY = 0
    _VT_I2 = 2
    _VT_I4 = 3
    _VT_R8 = 5
    _VT_BSTR = 8
    _VT_DISPATCH = 9
    _VT_ERROR = 10
    _VT_BOOL = 11
    _VT_UI4 = 19
    _VT_I8 = 20
    _DISP_E_PARAMNOTFOUND = -2147352572  # 0x80020004
    _DISPATCH_METHOD = 1
    _DISPATCH_PROPERTYGET = 2
    _DISPATCH_PROPERTYPUT = 4
    _DISPID_PROPERTYPUT = -3
    _MISSING = object()

    _kernel32.CreateJobObjectW.argtypes = [ctypes.c_void_p, wintypes.LPCWSTR]
    _kernel32.CreateJobObjectW.restype = wintypes.HANDLE
    _kernel32.SetInformationJobObject.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD]
    _kernel32.SetInformationJobObject.restype = wintypes.BOOL
    _kernel32.AssignProcessToJobObject.argtypes = [wintypes.HANDLE, wintypes.HANDLE]
    _kernel32.AssignProcessToJobObject.restype = wintypes.BOOL
    _kernel32.TerminateJobObject.argtypes = [wintypes.HANDLE, wintypes.UINT]
    _kernel32.TerminateJobObject.restype = wintypes.BOOL
    _kernel32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    _kernel32.OpenProcess.restype = wintypes.HANDLE
    _kernel32.CloseHandle.argtypes = [wintypes.HANDLE]
    _kernel32.CloseHandle.restype = wintypes.BOOL
    _kernel32.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
    _kernel32.WaitForSingleObject.restype = wintypes.DWORD
    _kernel32.CreateToolhelp32Snapshot.argtypes = [wintypes.DWORD, wintypes.DWORD]
    _kernel32.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
    _kernel32.Process32FirstW.argtypes = [wintypes.HANDLE, ctypes.POINTER(_PROCESSENTRY32W)]
    _kernel32.Process32FirstW.restype = wintypes.BOOL
    _kernel32.Process32NextW.argtypes = [wintypes.HANDLE, ctypes.POINTER(_PROCESSENTRY32W)]
    _kernel32.Process32NextW.restype = wintypes.BOOL
    _user32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
    _user32.GetWindowThreadProcessId.restype = wintypes.DWORD

    _ole32.CoInitializeEx.argtypes = [ctypes.c_void_p, wintypes.DWORD]
    _ole32.CoInitializeEx.restype = ctypes.c_int32
    _ole32.CoUninitialize.argtypes = []
    _ole32.CLSIDFromProgID.argtypes = [wintypes.LPCWSTR, ctypes.POINTER(_GUID)]
    _ole32.CLSIDFromProgID.restype = ctypes.c_int32
    _ole32.CoCreateInstance.argtypes = [
        ctypes.POINTER(_GUID), ctypes.c_void_p, wintypes.DWORD,
        ctypes.POINTER(_GUID), ctypes.POINTER(ctypes.c_void_p),
    ]
    _ole32.CoCreateInstance.restype = ctypes.c_int32
    _oleaut32.SysAllocString.argtypes = [wintypes.LPCWSTR]
    _oleaut32.SysAllocString.restype = ctypes.c_void_p
    _oleaut32.SysFreeString.argtypes = [ctypes.c_void_p]
    _oleaut32.VariantClear.argtypes = [ctypes.POINTER(_VARIANT)]
    _oleaut32.VariantClear.restype = ctypes.c_int32

    _RELEASE_FN = ctypes.WINFUNCTYPE(ctypes.c_uint32, ctypes.c_void_p)
    _ADDREF_FN = ctypes.WINFUNCTYPE(ctypes.c_uint32, ctypes.c_void_p)
    _GETIDS_FN = ctypes.WINFUNCTYPE(
        ctypes.c_int32, ctypes.c_void_p, ctypes.POINTER(_GUID),
        ctypes.POINTER(wintypes.LPCWSTR), ctypes.c_uint32, ctypes.c_uint32,
        ctypes.POINTER(ctypes.c_int32),
    )
    _INVOKE_FN = ctypes.WINFUNCTYPE(
        ctypes.c_int32, ctypes.c_void_p, ctypes.c_int32, ctypes.POINTER(_GUID),
        ctypes.c_uint32, ctypes.c_uint16, ctypes.POINTER(_DISPPARAMS),
        ctypes.POINTER(_VARIANT), ctypes.POINTER(_EXCEPINFO), ctypes.POINTER(ctypes.c_uint32),
    )

    def _vtable_fn(ptr, index, fn_type):
        vtbl = ctypes.cast(ptr, ctypes.POINTER(ctypes.c_void_p))[0]
        entry = ctypes.cast(vtbl, ctypes.POINTER(ctypes.c_void_p))[index]
        return fn_type(entry)

    def _make_variant(value):
        v = _VARIANT()
        if value is _MISSING:
            v.vt = _VT_ERROR
            v.u.scode = _DISP_E_PARAMNOTFOUND
        elif value is None:
            v.vt = _VT_EMPTY
        elif isinstance(value, bool):
            v.vt = _VT_BOOL
            v.u.boolVal = -1 if value else 0
        elif isinstance(value, int):
            v.vt = _VT_I4
            v.u.lVal = value
        elif isinstance(value, float):
            v.vt = _VT_R8
            v.u.dblVal = value
        elif isinstance(value, str):
            v.vt = _VT_BSTR
            v.u.bstrVal = _oleaut32.SysAllocString(value)
        elif isinstance(value, _ComDispatch):
            v.vt = _VT_DISPATCH
            v.u.pdispVal = value.ptr
            _vtable_fn(value.ptr, 1, _ADDREF_FN)(value.ptr)
        else:
            raise TypeError(f"Unsupported COM argument: {type(value)}")
        return v

    def _unpack_variant(v):
        vt = v.vt
        if vt == _VT_EMPTY:
            return None
        if vt == _VT_BOOL:
            return bool(v.u.boolVal)
        if vt in (_VT_I2, _VT_I4, _VT_UI4):
            return int(v.u.lVal)
        if vt == _VT_I8:
            return int(v.u.llVal)
        if vt == _VT_R8:
            return float(v.u.dblVal)
        if vt == _VT_BSTR:
            return ctypes.wstring_at(v.u.bstrVal) if v.u.bstrVal else ""
        if vt == _VT_DISPATCH and v.u.pdispVal:
            ptr = v.u.pdispVal
            v.vt = _VT_EMPTY  # Transfer ownership to _ComDispatch.
            v.u.pdispVal = None
            return _ComDispatch(ptr)
        return None

    class _ComDispatch:
        def __init__(self, ptr):
            self.ptr = ptr
            self._ids = {}

        def _dispid(self, name):
            if name in self._ids:
                return self._ids[name]
            arr = (wintypes.LPCWSTR * 1)(name)
            dispid = ctypes.c_int32()
            hr = _vtable_fn(self.ptr, 5, _GETIDS_FN)(
                self.ptr, ctypes.byref(_IID_NULL), arr, 1, 0x0400, ctypes.byref(dispid)
            )
            if hr < 0:
                raise OSError(f"COM GetIDsOfNames({name}) failed: 0x{hr & 0xFFFFFFFF:08X}")
            self._ids[name] = dispid.value
            return dispid.value

        def _invoke(self, name, flags, *args):
            dispid = self._dispid(name)
            # COM DISPPARAMS stores positional arguments in reverse order.
            variants = [_make_variant(arg) for arg in reversed(args)]
            arr = (_VARIANT * len(variants))(*variants) if variants else None
            params = _DISPPARAMS()
            params.rgvarg = arr
            params.cArgs = len(variants)
            named = None
            if flags == _DISPATCH_PROPERTYPUT:
                named = (ctypes.c_int32 * 1)(_DISPID_PROPERTYPUT)
                params.rgdispidNamedArgs = named
                params.cNamedArgs = 1
            result = _VARIANT()
            excep = _EXCEPINFO()
            arg_err = ctypes.c_uint32()
            try:
                hr = _vtable_fn(self.ptr, 6, _INVOKE_FN)(
                    self.ptr, dispid, ctypes.byref(_IID_NULL), 0x0400, flags,
                    ctypes.byref(params), ctypes.byref(result), ctypes.byref(excep), ctypes.byref(arg_err),
                )
                if hr < 0:
                    raise OSError(f"COM Invoke({name}) failed: 0x{hr & 0xFFFFFFFF:08X}")
                return _unpack_variant(result)
            finally:
                for i in range(len(variants)):
                    _oleaut32.VariantClear(ctypes.byref(arr[i]))
                _oleaut32.VariantClear(ctypes.byref(result))
                for bstr in (excep.bstrSource, excep.bstrDescription, excep.bstrHelpFile):
                    if bstr:
                        _oleaut32.SysFreeString(bstr)

        def get(self, name, *args):
            return self._invoke(name, _DISPATCH_PROPERTYGET, *args)

        def set(self, name, value):
            self._invoke(name, _DISPATCH_PROPERTYPUT, value)

        def call(self, name, *args):
            return self._invoke(name, _DISPATCH_METHOD, *args)

        def release(self):
            if self.ptr:
                ptr, self.ptr = self.ptr, None
                try:
                    _vtable_fn(ptr, 2, _RELEASE_FN)(ptr)
                except Exception:
                    pass

        def __del__(self):
            self.release()

    def _progid_clsid(prog_id):
        clsid = _GUID()
        hr = _ole32.CLSIDFromProgID(prog_id, ctypes.byref(clsid))
        return clsid if hr >= 0 else None

    def _create_com(prog_id):
        clsid = _progid_clsid(prog_id)
        if clsid is None:
            return None
        ptr = ctypes.c_void_p()
        hr = _ole32.CoCreateInstance(
            ctypes.byref(clsid), None, 4,  # CLSCTX_LOCAL_SERVER
            ctypes.byref(_IID_IDISPATCH), ctypes.byref(ptr),
        )
        if hr < 0 or not ptr.value:
            return None
        return _ComDispatch(ptr.value)

    def _snapshot_pids():
        snap = _kernel32.CreateToolhelp32Snapshot(2, 0)
        if snap == wintypes.HANDLE(-1).value or not snap:
            return {}
        try:
            entry = _PROCESSENTRY32W()
            entry.dwSize = ctypes.sizeof(_PROCESSENTRY32W)
            result = {}
            if _kernel32.Process32FirstW(snap, ctypes.byref(entry)):
                while True:
                    result[entry.th32ProcessID] = entry.szExeFile.lower()
                    if not _kernel32.Process32NextW(snap, ctypes.byref(entry)):
                        break
            return result
        finally:
            _kernel32.CloseHandle(snap)

    def _hwnd_pid(hwnd):
        if not hwnd:
            return 0
        pid = wintypes.DWORD()
        _user32.GetWindowThreadProcessId(wintypes.HWND(int(hwnd)), ctypes.byref(pid))
        return int(pid.value)

    def _create_job():
        job = _kernel32.CreateJobObjectW(None, None)
        if not job:
            raise OSError("Cannot isolate preview process")
        limits = _JOBOBJECT_EXTENDED_LIMIT_INFORMATION()
        limits.BasicLimitInformation.LimitFlags = 0x2000  # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        if not _kernel32.SetInformationJobObject(job, 9, ctypes.byref(limits), ctypes.sizeof(limits)):
            _kernel32.CloseHandle(job)
            raise OSError("Cannot configure preview job")
        return job

    def _attach_job(job, pid):
        proc = _kernel32.OpenProcess(0x0101, False, pid)
        if not proc:
            raise OSError("Cannot open preview engine process")
        try:
            if not _kernel32.AssignProcessToJobObject(job, proc):
                raise OSError("Cannot isolate preview engine")
        finally:
            _kernel32.CloseHandle(proc)

    def _watch_parent(job, parent_pid):
        handle = _kernel32.OpenProcess(0x00100000, False, parent_pid)  # SYNCHRONIZE
        if not handle:
            return
        def _wait():
            try:
                _kernel32.WaitForSingleObject(handle, 0xFFFFFFFF)
                _kernel32.TerminateJobObject(job, 1)
            finally:
                _kernel32.CloseHandle(handle)
                os._exit(1)
        threading.Thread(target=_wait, daemon=True).start()


def _check_xls_values(document):
    """BIFF has no safe in-place way to strip formulas. Use the cached grid instead."""
    import struct
    from xlrd import biffh
    formula_records = {
        *biffh.XL_FORMULA_OPCODES, biffh.XL_ARRAY, biffh.XL_ARRAY2, biffh.XL_SHRFMLA,
        biffh.XL_NAME, biffh.XL_CF, biffh.XL_FILEPASS, biffh.XL_TABLEOP,
        biffh.XL_TABLEOP2, biffh.XL_TABLEOP_B2,
    }
    with document.openstream("Workbook" if document.exists("Workbook") else "Book") as stream:
        while header := stream.read(4):
            if len(header) != 4:
                if not any(header):  # BIFF streams may end with zero padding.
                    break
                raise RenderUnavailable("无法确认旧版 Excel 的公式状态")
            code, size = struct.unpack("<HH", header)
            data = stream.read(size)
            # A BIFF8 built-in print/filter name with a single Area3d token
            # refers to a fixed rectangle, not a calculation.
            if (code == biffh.XL_NAME and len(data) == size == 27 and data[0] & 0x20
                    and data[3:6] == b"\x01\x0b\x00" and data[14] == 0
                    and data[15] in (6, 7, 13) and data[16] == 0x3B):
                continue
            if code in formula_records or len(data) != size:
                raise RenderUnavailable("旧版 Excel 可能含公式，仅显示已保存的值")


def _freeze_xlsx_copy(path, sheets):
    """Keep cell styles and cached values, never pass live cell formulas to Office."""
    from xml.dom import minidom
    frozen = path.with_suffix(".frozen.xlsx")
    with zipfile.ZipFile(path) as src, zipfile.ZipFile(frozen, "w", zipfile.ZIP_DEFLATED) as dst:
        for part in src.infolist():
            name = part.filename.lower()
            if name == "xl/calcchain.xml":
                continue
            data = src.read(part)
            if name in sheets or name in ("xl/_rels/workbook.xml.rels", "[content_types].xml"):
                # Keep namespace declarations used by Excel's compatibility attributes.
                with minidom.parseString(data) as doc:
                    if name in sheets:
                        for formula in doc.getElementsByTagNameNS("*", "f"):
                            cell = formula.parentNode
                            cached = cell.getElementsByTagNameNS(formula.namespaceURI, "v")
                            if cell.localName != "c" or not cached or (not cached[0].firstChild and cell.getAttribute("t") != "str"):
                                raise RenderUnavailable("工作簿含未保存结果的公式，已阻止自动计算")
                            cell.removeChild(formula)
                    else:
                        for node in list(doc.documentElement.childNodes):
                            if node.nodeType == node.ELEMENT_NODE and (
                                node.getAttribute("Type").endswith("/calcChain")
                                or node.getAttribute("PartName").lower() == "/xl/calcchain.xml"
                            ):
                                doc.documentElement.removeChild(node)
                    data = doc.toxml(encoding="utf-8")
            dst.writestr(part.filename, data)
    frozen.replace(path)  # Both files are disposable preview copies.


_FIXED_RANGE = re.compile(
    r"(?:(?:'(?:[^']|'')+'|[\w.]+)!)?"
    r"(?:\$?[A-Z]{1,3}\$?\d+(?::\$?[A-Z]{1,3}\$?\d+)?|\$?[A-Z]{1,3}:\$?[A-Z]{1,3}|\$?\d+:\$?\d+)", re.I
)


def safe_copy(path, destination):
    """Do not open active content or external resources in a full Office engine."""
    from file_preview import MAX_FILE, xml_part

    # Inspect the exact bytes that the engine will open, even if the source is
    # being edited concurrently. All copies live in our disposable directory.
    shutil.copyfile(path, destination)
    path = destination
    ext = path.suffix.lower()
    if ext == ".ppt":
        import olefile
        from ppt_text import records
        with olefile.OleFileIO(str(path)) as document:
            if any(any(part.lower() in {"vba", "macros", "objectpool"} for part in name) for name in document.listdir()):
                raise RenderUnavailable("含宏或嵌入对象的旧版 PPT 使用文字预览")
            with document.openstream("PowerPoint Document") as stream:
                data = stream.read(MAX_FILE + 1)
            if len(data) > MAX_FILE:
                raise RenderUnavailable("旧版 PPT 内部数据超过原样预览限制")
        def inspect(start, end, depth=0):
            if depth > 32:
                raise RenderUnavailable("旧版 PPT 内部结构过深")
            for flags, kind, body, stop in records(data, start, end):
                if kind == 0x0409:  # MS-PPT ExObjList: external/embedded objects.
                    if any(child_kind != 0x040A for _, child_kind, _, _ in records(data, body, stop)):
                        raise RenderUnavailable("含外部资源或嵌入对象的旧版 PPT 使用文字预览")
                if flags & 15 == 15:
                    inspect(body, stop, depth + 1)
        inspect(0, len(data))
    elif ext == ".xls":
        import olefile
        with olefile.OleFileIO(str(path)) as document:
            if any(any(part.lower() in {"_vba_project_cur", "vba", "macros", "objectpool"} for part in name) for name in document.listdir()):
                raise RenderUnavailable("含宏或嵌入对象的旧版 Excel 仅使用表格预览")
            _check_xls_values(document)
    else:
        formula_sheets = set()
        with zipfile.ZipFile(path) as archive:
            parts = archive.infolist()
            if len(parts) > 4096 or sum(part.file_size for part in parts) > 128 * 1024 * 1024:
                raise RenderUnavailable("文档内部数据超过原样预览限制")
            for part in parts:
                name = part.filename.lower()
                if any(value in name for value in ("vbaproject", "activex/", "embeddings/", "externallinks/", "connections.xml", "querytables/", "macrosheets/")):
                    raise RenderUnavailable("含活动内容或嵌入对象的文档使用文字预览")
                if not name.endswith((".xml", ".rels")):
                    continue
                root = xml_part(archive, part.filename)
                instructions = []
                for node in root.iter():
                    if name.endswith(".rels") and node.get("TargetMode", "").lower() == "external" and not node.get("Type", "").endswith("/hyperlink"):
                        raise RenderUnavailable("文档含外部图片、模板或链接数据，已使用文字预览")
                    tag = node.tag.rsplit("}", 1)[-1]
                    if ext == ".xlsx":
                        if tag == "f" and name.startswith("xl/worksheets/"):
                            formula_sheets.add(name)
                        elif tag == "cfvo" and node.get("type") == "formula":
                            raise RenderUnavailable("条件格式含阈值公式，已阻止自动计算")
                        elif tag in {"definedName", "f", "formula", "formula1", "formula2",
                                     "calculatedColumnFormula", "totalsRowFormula"}:
                            expression = (node.text or "").strip()
                            if not (_FIXED_RANGE.fullmatch(expression) or re.fullmatch(r'-?\d+(?:\.\d+)?|"(?:[^"]|"")*"', expression)):
                                raise RenderUnavailable("工作簿含附加公式，已阻止自动计算")
                    if tag in {"altChunk", "oleObject", "OLEObject", "control", "dataSource"}:
                        raise RenderUnavailable("文档含活动内容，已使用文字预览")
                    if tag == "instrText":
                        instructions.append(node.text or "")
                    if tag == "fldChar":
                        instructions.append(" ")
                    instructions.extend(" " + v + " " for k, v in node.attrib.items() if k.endswith("}instr"))
                if re.search(r"\b(?:DDE(?:AUTO)?|INCLUDETEXT|INCLUDEPICTURE|LINK|DATABASE)\b", "".join(instructions), re.I):
                    raise RenderUnavailable("文档含外部字段，已使用文字预览")
        if formula_sheets:
            _freeze_xlsx_copy(path, formula_sheets)


def libreoffice_path():
    for command in ("soffice.com", "soffice.exe"):
        executable = shutil.which(command)
        if executable:
            return executable
    for variable in ("ProgramFiles", "ProgramFiles(x86)"):
        candidate = Path(os.environ.get(variable, "C:/Program Files")) / "LibreOffice/program/soffice.com"
        if candidate.is_file():
            return str(candidate)
    return ""


# ---- Persistent Warm Helper Process (runs inside isolated Win32 JobObject) ----

def _convert_libreoffice(job, source, output, profile, soffice, kind):
    profile_path = Path(profile)
    (profile_path / "user").mkdir(parents=True, exist_ok=True)
    (profile_path / "user/registrymodifications.xcu").write_text(
        '<oor:items xmlns:oor="http://openoffice.org/2001/registry">'
        '<item oor:path="/org.openoffice.Office.Common/Security/Scripting">'
        '<prop oor:name="MacroSecurityLevel" oor:op="fuse"><value>3</value></prop></item></oor:items>',
        encoding="utf-8",
    )
    profile_uri = profile_path.resolve().as_uri()
    if kind == "word":
        flt = "pdf:writer_pdf_Export"
    elif kind == "excel":
        flt = "pdf:calc_pdf_Export"
    else:
        flt = 'pdf:impress_pdf_Export:{"ExportHiddenSlides":{"type":"boolean","value":"true"}}'
    proc = subprocess.Popen(
        [soffice, f"-env:UserInstallation={profile_uri}", "--headless", "--nologo", "--nodefault",
         "--norestore", "--convert-to", flt, "--outdir", str(Path(output).parent), str(source)],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        creationflags=subprocess.CREATE_NO_WINDOW,
    )
    try:
        _attach_job(job, proc.pid)
    except OSError:
        pass
    proc.wait()
    return proc.returncode == 0 and Path(output).is_file() and Path(output).stat().st_size > 0


def helper_main(parent_pid=None):
    """Isolated COM conversion loop. Owned by a Win32 JobObject; keeps Word & Excel warm."""
    if os.name != "nt":
        return
    sys.stdin.reconfigure(encoding="utf-8")
    sys.stdout.reconfigure(encoding="utf-8")
    _ole32.CoInitializeEx(None, 2)  # COINIT_APARTMENTTHREADED
    job = _create_job()
    if parent_pid:
        _watch_parent(job, int(parent_pid))

    # Warm multi-instance COM servers (Word & Excel). PowerPoint is single-instance so
    # it is never kept open while idle (protecting user-launched PowerPoint sessions).
    warm = {}  # kind -> (prog_id, app, old_options)
    last_used = {}
    lock = threading.Lock()

    def close_warm(kind):
        entry = warm.pop(kind, None)
        if not entry:
            return
        _, app, old_options = entry
        try:
            if kind == "word" and old_options:
                opts = app.get("Options")
                if opts:
                    opts.set("UpdateLinksAtOpen", old_options[0])
                    opts.set("UpdateFieldsAtPrint", old_options[1])
                    opts.set("UpdateLinksAtPrint", old_options[2])
                    opts.set("SaveNormalPrompt", old_options[3])
                    opts.release()
        except Exception:
            pass
        try:
            app.call("Quit")
        except Exception:
            pass
        app.release()

    def find_new_pid(prog_id, app, existing):
        hwnd = 0
        try:
            hwnd = app.get("HWND") or 0
        except Exception:
            hwnd = 0
        pid = _hwnd_pid(hwnd)
        if not pid:
            exe_map = {
                "Word.Application": "winword.exe",
                "PowerPoint.Application": "powerpnt.exe",
                "Excel.Application": "excel.exe",
                "kwps.Application": "wps.exe",
                "kwpp.Application": "wpp.exe",
                "wpp.Application": "wpp.exe",
                "ket.Application": "et.exe",
            }
            target_exe = exe_map.get(prog_id, "")
            if target_exe:
                after = _snapshot_pids()
                created = [p for p, name in after.items() if name == target_exe and p not in existing]
                if len(created) == 1:
                    pid = created[0]
        if not pid or pid in existing:
            return 0
        return pid

    def acquire_warm(kind, prog_ids):
        if kind in warm:
            prog_id, app, _ = warm[kind]
            try:
                _ = app.get("Visible")  # Fast liveness ping.
                return prog_id, app, False
            except Exception:
                close_warm(kind)
        busy = False
        for prog_id in prog_ids:
            if _progid_clsid(prog_id) is None:
                continue
            existing = _snapshot_pids()
            app = _create_com(prog_id)
            if app is None:
                continue
            pid = find_new_pid(prog_id, app, existing)
            if not pid:
                app.release()
                busy = True
                continue
            try:
                _attach_job(job, pid)
                app.set("AutomationSecurity", 3)  # msoAutomationSecurityForceDisable
                old_options = None
                if kind == "word":
                    app.set("Visible", False)
                    app.set("DisplayAlerts", 0)
                    opts = app.get("Options")
                    if opts:
                        old_options = (
                            opts.get("UpdateLinksAtOpen"),
                            opts.get("UpdateFieldsAtPrint"),
                            opts.get("UpdateLinksAtPrint"),
                            opts.get("SaveNormalPrompt"),
                        )
                        opts.set("UpdateLinksAtOpen", False)
                        opts.set("UpdateFieldsAtPrint", False)
                        opts.set("UpdateLinksAtPrint", False)
                        opts.set("SaveNormalPrompt", False)
                        opts.release()
                elif kind == "excel":
                    app.set("Visible", False)
                    app.set("DisplayAlerts", False)
                    try:
                        app.set("ScreenUpdating", False)
                        app.set("EnableEvents", False)
                        app.set("AskToUpdateLinks", False)
                    except Exception:
                        pass
                warm[kind] = (prog_id, app, old_options)
                last_used[kind] = time.monotonic()
                return prog_id, app, False
            except Exception:
                try:
                    app.call("Quit")
                except Exception:
                    pass
                app.release()
        return None, None, busy

    def convert_word(source, output):
        prog_id, app, busy = acquire_warm("word", ("Word.Application", "kwps.Application"))
        if app is None:
            return ("busy" if busy else ""), None
        doc = None
        try:
            docs = app.get("Documents")
            doc = docs.call(
                "Open",
                source, False, True, False,
                _MISSING, _MISSING, False, _MISSING, _MISSING, _MISSING, _MISSING,
                False, False, _MISSING, True, _MISSING,
            )
            docs.release()
            doc.call("ExportAsFixedFormat", output, 17, False)
            if Path(output).is_file() and Path(output).stat().st_size > 0:
                last_used["word"] = time.monotonic()
                return prog_id, None
            return "", None
        except Exception as err:
            if Path(output).is_file():
                try:
                    Path(output).unlink()
                except OSError:
                    pass
            # If the cached Word session broke, drop it so next call starts fresh.
            close_warm("word")
            return "", str(err)
        finally:
            if doc is not None:
                try:
                    doc.call("Close", 0)
                except Exception:
                    pass
                doc.release()

    def convert_excel(source, output):
        prog_id, app, busy = acquire_warm("excel", ("Excel.Application", "ket.Application"))
        if app is None:
            return ("busy" if busy else ""), None
        wb = None
        try:
            wbs = app.get("Workbooks")
            # Open(Filename, UpdateLinks=0, ReadOnly=True, Format=Missing, Password=Missing,
            #      WriteResPassword=Missing, IgnoreReadOnlyRecommended=True)
            wb = wbs.call("Open", source, 0, True, _MISSING, _MISSING, _MISSING, True)
            wbs.release()
            # ExportAsFixedFormat(Type=0 (xlTypePDF), Filename=output, Quality=0 (Standard),
            #                     IncludeDocProperties=False, IgnorePrintAreas=False)
            wb.call("ExportAsFixedFormat", 0, output, 0, False, False)
            if Path(output).is_file() and Path(output).stat().st_size > 0:
                last_used["excel"] = time.monotonic()
                return prog_id, None
            return "", None
        except Exception as err:
            if Path(output).is_file():
                try:
                    Path(output).unlink()
                except OSError:
                    pass
            close_warm("excel")
            return "", str(err)
        finally:
            if wb is not None:
                try:
                    wb.call("Close", False)
                except Exception:
                    pass
                wb.release()

    def convert_ppt(source, output):
        busy = False
        for prog_id in ("PowerPoint.Application", "kwpp.Application", "wpp.Application"):
            if _progid_clsid(prog_id) is None:
                continue
            existing = _snapshot_pids()
            app = _create_com(prog_id)
            if app is None:
                continue
            pid = find_new_pid(prog_id, app, existing)
            if not pid:
                app.release()
                busy = True
                continue
            pres = None
            try:
                _attach_job(job, pid)
                app.set("AutomationSecurity", 3)
                app.set("DisplayAlerts", 1)
                presentations = app.get("Presentations")
                pres = presentations.call("Open", source, -1, 0, 0)
                presentations.release()
                slides = pres.get("Slides")
                count = int(slides.get("Count") or 0)
                for idx in range(1, count + 1):
                    slide = slides.call("Item", idx)
                    trans = slide.get("SlideShowTransition")
                    trans.set("Hidden", 0)
                    trans.release()
                    slide.release()
                slides.release()
                if count > 0:
                    po = pres.get("PrintOptions")
                    po.set("PrintHiddenSlides", -1)
                    ranges = po.get("Ranges")
                    ranges.call("ClearAll")
                    rng = ranges.call("Add", 1, count)
                    # ExportAsFixedFormat(Path, FixedFormatType=2(PDF), Intent=1(Screen),
                    # FrameSlides=0, HandoutOrder=1, OutputType=1(Slides), PrintHiddenSlides=-1,
                    # PrintRange=rng, RangeType=4(PrintSlideRange))
                    pres.call("ExportAsFixedFormat", output, 2, 1, 0, 1, 1, -1, rng, 4)
                    rng.release()
                    ranges.release()
                    po.release()
                else:
                    pres.call("ExportAsFixedFormat", output, 2)
                pres.set("Saved", -1)
                if Path(output).is_file() and Path(output).stat().st_size > 0:
                    return prog_id, None
            except Exception:
                if Path(output).is_file():
                    try:
                        Path(output).unlink()
                    except OSError:
                        pass
            finally:
                if pres is not None:
                    try:
                        pres.call("Close")
                    except Exception:
                        pass
                    pres.release()
                try:
                    app.call("Quit")
                except Exception:
                    pass
                app.release()
        return ("busy" if busy else ""), None

    # Only stdin runs off-thread. COM creation, use and cleanup stay on the STA.
    requests = queue.Queue(maxsize=1)

    def read_requests():
        try:
            for line in sys.stdin:
                requests.put(line)
        finally:
            requests.put(None)

    threading.Thread(target=read_requests, daemon=True).start()
    try:
        while True:
            now = time.monotonic()
            for k in list(warm):
                if now - last_used.get(k, 0) >= 120:
                    close_warm(k)
            timeout = min((last_used[k] + 120 - now for k in warm), default=None)
            try:
                line = requests.get(timeout=timeout)
            except queue.Empty:
                continue
            if line is None:
                break
            line = line.strip()
            if not line:
                continue
            try:
                req = json.loads(line)
            except Exception:
                continue
            if req.get("op") == "quit":
                break
            source = req["source"]
            output = req["output"]
            profile = req["profile"]
            soffice = req.get("libreoffice") or ""
            ext = Path(source).suffix.lower()
            kind = "word" if ext == ".docx" else "excel" if ext in (".xlsx", ".xls") else "ppt"
            with lock:
                if kind == "word":
                    engine_name, _ = convert_word(source, output)
                elif kind == "excel":
                    engine_name, _ = convert_excel(source, output)
                else:
                    engine_name, _ = convert_ppt(source, output)
                if (not engine_name or engine_name == "busy") and soffice:
                    if _convert_libreoffice(job, source, output, profile, soffice, kind):
                        engine_name = "LibreOffice"
            sys.stdout.write(json.dumps({"engine": engine_name}) + "\n")
            sys.stdout.flush()
    finally:
        for k in list(warm.keys()):
            close_warm(k)
        _kernel32.TerminateJobObject(job, 0)
        _kernel32.CloseHandle(job)
        _ole32.CoUninitialize()


# ---- Parent-side helper manager ----

_helper = None


def _kill_helper():
    global _helper
    proc, _helper = _helper, None
    if proc is not None:
        try:
            proc.kill()
        except Exception:
            pass
        try:
            proc.wait(timeout=3)
        except Exception:
            pass


atexit.register(_kill_helper)


def _ensure_helper():
    global _helper
    if _helper is not None and _helper.poll() is None:
        return _helper
    _kill_helper()
    if getattr(sys, "frozen", False):
        cmd = [sys.executable, "--office-helper", str(os.getpid())]
    else:
        cmd = [sys.executable, str(Path(__file__).resolve()), "--office-helper", str(os.getpid())]
    _helper = subprocess.Popen(
        cmd,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        text=True,
        encoding="utf-8",
        creationflags=subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0,
    )
    return _helper


def _read_line_timeout(pipe, timeout):
    result = [None]
    def _reader():
        try:
            result[0] = pipe.readline()
        except Exception:
            result[0] = ""
    t = threading.Thread(target=_reader, daemon=True)
    t.start()
    t.join(timeout)
    if t.is_alive():
        return None
    return result[0]


def convert(source, output, profile):
    if os.name != "nt":
        raise RenderUnavailable("原样预览需要本机安装 Office、WPS 或 LibreOffice")
    profile.mkdir(exist_ok=True)
    soffice = libreoffice_path()
    payload = json.dumps({
        "source": str(source),
        "output": str(output),
        "profile": str(profile),
        "libreoffice": soffice,
    }) + "\n"
    proc = _ensure_helper()
    try:
        proc.stdin.write(payload)
        proc.stdin.flush()
    except OSError:
        _kill_helper()
        proc = _ensure_helper()
        try:
            proc.stdin.write(payload)
            proc.stdin.flush()
        except OSError as err:
            _kill_helper()
            raise RenderUnavailable("本机排版引擎暂不可用，已使用文字预览") from err
    line = _read_line_timeout(proc.stdout, 22.0)
    if line is None:
        _kill_helper()
        raise RenderUnavailable("本机排版渲染超时，已使用文字预览")
    if not line:
        _kill_helper()
        raise RenderUnavailable("原样预览需要可用的 Office、WPS 或 LibreOffice；当前已使用文字预览")
    try:
        engine = json.loads(line).get("engine", "")
    except Exception:
        _kill_helper()
        engine = ""
    if engine == "busy":
        raise RenderUnavailable("本机排版引擎正在使用，已使用文字预览；关闭对应 Office/WPS 窗口后可重试")
    if not engine or not output.is_file() or not output.stat().st_size:
        raise RenderUnavailable("原样预览需要可用的 Office、WPS 或 LibreOffice；当前已使用文字预览")


# The worker is serial. Cache PDFs in memory, bounded to 16 files / 128 MB / 15 min.
# Disposable source copies and PDFs are removed immediately after conversion.
_cache = OrderedDict()


def rendered_preview(path, page, images, dpi=160):
    from file_preview import image_preview

    stat = path.stat()
    key = (str(path.resolve()), stat.st_size, stat.st_mtime_ns, stat.st_ctime_ns)
    now = time.monotonic()
    for old_key, (_, accessed) in list(_cache.items()):
        if now - accessed > 900 or (old_key[0] == key[0] and old_key != key):
            _cache.pop(old_key)
    if key in _cache:
        pdf, _ = _cache.pop(key)
    else:
        try:
            with tempfile.TemporaryDirectory(prefix="office-layout-") as directory:
                source = Path(directory) / ("preview" + path.suffix.lower())
                output = Path(directory) / "preview.pdf"
                safe_copy(path, source)
                convert(source, output, Path(directory) / "profile")
                if output.stat().st_size > 48 * 1024 * 1024:
                    raise RenderUnavailable("排版结果超过 48 MB，已使用文字预览")
                pdf = output.read_bytes()
            current = path.stat()
            if (current.st_size, current.st_mtime_ns, current.st_ctime_ns) != key[1:]:
                raise RenderUnavailable("文件在预览期间发生变化，请重新预览")
        except (OSError, ValueError, zipfile.BadZipFile, KeyError, ET.ParseError) as error:
            raise RenderUnavailable("本机排版渲染暂不可用，已使用文字预览") from error
    while len(_cache) >= 16 or sum(len(value[0]) for value in _cache.values()) + len(pdf) > 128 * 1024 * 1024:
        _cache.popitem(last=False)
    _cache[key] = (pdf, now)
    result = image_preview(pdf, page, images, dpi=dpi)
    result["notice"] = "本机 1:1 原样预览 · 保留分页、字体、图表与排版，支持缩放与划词复制。"
    return result


if __name__ == "__main__":
    if len(sys.argv) >= 2 and sys.argv[1] == "--office-helper":
        helper_main(int(sys.argv[2]) if len(sys.argv) >= 3 else None)
