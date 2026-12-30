//! Windows OLE calls the drop target on the window thread. wry 0.55 asks the
//! source for CF_HDROP again in Drop, when it may already be waiting for us.
//! Keep only this gesture's paths and finish Drop without calling the source.
use super::PendingDrop;
use std::{cell::RefCell, ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use tauri::{Emitter, EventTarget, Manager, PhysicalPosition, WebviewWindow};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
use windows_core::{implement, Ref, Result};
use windows_webview::Win32::{
    Foundation::{E_POINTER, HWND, LPARAM, LRESULT, POINT, POINTL, WPARAM},
    Graphics::Gdi::ScreenToClient,
    System::{
        Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL},
        Ole::{
            IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
            CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE,
        },
        SystemServices::MODIFIERKEYS_FLAGS,
    },
    UI::{
        Shell::{DefSubclassProc, DragQueryFileW, RemoveWindowSubclass, SetWindowSubclass, HDROP},
        WindowsAndMessaging::{EnumChildWindows, GetParent, IsChild, WM_DESTROY},
    },
};

const DROP: &str = "tauri://drag-drop";
const LEAVE: &str = "tauri://drag-leave";

#[derive(Clone, serde::Serialize)]
struct Event {
    #[serde(skip)]
    name: &'static str,
    paths: Vec<PathBuf>,
    position: PhysicalPosition<i32>,
}

pub fn install(window: &WebviewWindow) {
    let app = window.app_handle().clone();
    let label = window.label().to_owned();
    let (tx, mut rx) = unbounded_channel::<Event>();
    // Preserve ordering and keep WebView2 calls outside the OLE callback.
    tauri::async_runtime::spawn(async move {
        while let Some(event) = rx.recv().await {
            if event.name == DROP {
                app.state::<PendingDrop>().record(&event.paths);
            }
            let _ = app.emit_to(EventTarget::labeled(&label), event.name, &event);
        }
    });
    if let Err(error) = window.with_webview(move |view| unsafe {
        let mut parent = HWND::default();
        if view.controller().ParentWindow(&mut parent).is_err() || parent.0.is_null() {
            return;
        }
        let target: IDropTarget = Target {
            parent,
            tx,
            paths: RefCell::default(),
        }
        .into();
        // EnumChildWindows is synchronous. Only replace existing targets inside
        // this WebView2 container, leaving other windows and the shell untouched.
        let _ = EnumChildWindows(
            Some(parent),
            Some(register),
            LPARAM(&target as *const _ as isize),
        );
    }) {
        eprintln!("无法初始化文件拖入：{error}");
    }
}

unsafe extern "system" fn register(hwnd: HWND, param: LPARAM) -> windows_core::BOOL {
    // WebView2 can host a child on another thread. In that case only its
    // parent can run our cleanup hook. Use a distinct id for each target.
    let id = hwnd.0 as usize;
    let mut owner = hwnd;
    if !SetWindowSubclass(owner, Some(release_on_destroy), id, 0).as_bool() {
        let Ok(parent) = GetParent(hwnd) else {
            return true.into();
        };
        owner = parent;
        if !SetWindowSubclass(owner, Some(release_on_destroy), id, 0).as_bool() {
            return true.into();
        }
    }
    if RevokeDragDrop(hwnd).is_err() {
        let _ = RemoveWindowSubclass(owner, Some(release_on_destroy), id);
        return true.into();
    }
    // RegisterDragDrop retains its own COM reference.
    if let Err(error) = RegisterDragDrop(hwnd, &*(param.0 as *const IDropTarget)) {
        let _ = RemoveWindowSubclass(owner, Some(release_on_destroy), id);
        eprintln!("无法注册文件拖入：{error}");
    }
    true.into()
}

unsafe extern "system" fn release_on_destroy(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_DESTROY {
        let _ = RemoveWindowSubclass(hwnd, Some(release_on_destroy), id);
        let target = HWND(id as _);
        if target == hwnd || IsChild(hwnd, target).as_bool() {
            let _ = RevokeDragDrop(target);
        }
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

fn read_paths(data: &IDataObject) -> Vec<PathBuf> {
    let format = FORMATETC {
        cfFormat: CF_HDROP.0,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    };
    unsafe {
        let Ok(mut medium) = data.GetData(&format) else {
            return vec![];
        };
        let mut paths = Vec::new();
        if medium.tymed == format.tymed && !medium.u.hGlobal.0.is_null() {
            let files = HDROP(medium.u.hGlobal.0);
            for i in 0..DragQueryFileW(files, u32::MAX, None) {
                let len = DragQueryFileW(files, i, None);
                let mut buf = vec![0; len as usize + 1];
                if len > 0 && DragQueryFileW(files, i, Some(&mut buf)) == len {
                    paths.push(PathBuf::from(OsString::from_wide(&buf[..len as usize])));
                }
            }
        }
        // The medium belongs to OLE and may have a custom release handler.
        ReleaseStgMedium(&mut medium);
        paths
    }
}

#[implement(IDropTarget)]
struct Target {
    parent: HWND,
    tx: UnboundedSender<Event>,
    paths: RefCell<Vec<PathBuf>>,
}

impl Target {
    fn send(&self, name: &'static str, paths: Vec<PathBuf>, pt: &POINTL) -> bool {
        let mut point = POINT { x: pt.x, y: pt.y };
        if name != LEAVE && !unsafe { ScreenToClient(self.parent, &mut point) }.as_bool() {
            return false;
        }
        self.tx
            .send(Event {
                name,
                paths,
                position: PhysicalPosition::new(point.x, point.y),
            })
            .is_ok()
    }
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        self.paths.take();
        let effect = unsafe { effect.as_mut() }.ok_or(E_POINTER)?;
        let paths = if effect.contains(DROPEFFECT_COPY) {
            data.as_ref().map(read_paths).unwrap_or_default()
        } else {
            vec![]
        };
        *effect = if !paths.is_empty() && self.send("tauri://drag-enter", paths.clone(), pt) {
            self.paths.replace(paths);
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        };
        Ok(())
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let effect = unsafe { effect.as_mut() }.ok_or(E_POINTER)?;
        *effect = if !self.paths.borrow().is_empty()
            && effect.contains(DROPEFFECT_COPY)
            && self.send("tauri://drag-over", vec![], pt)
        {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        };
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        if !self.paths.take().is_empty() {
            self.send(LEAVE, vec![], &POINTL::default());
        }
        Ok(())
    }

    fn Drop(
        &self,
        _: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let paths = self.paths.take();
        let effect = unsafe { effect.as_mut() }.ok_or(E_POINTER)?;
        *effect = if paths.is_empty() {
            DROPEFFECT_NONE
        } else if effect.contains(DROPEFFECT_COPY) && self.send(DROP, paths, pt) {
            DROPEFFECT_COPY
        } else {
            self.send(LEAVE, vec![], pt);
            DROPEFFECT_NONE
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_core::HSTRING;
    use windows_webview::Win32::{
        System::Ole::{OleInitialize, OleUninitialize},
        UI::{
            Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName},
            WindowsAndMessaging::GetDesktopWindow,
        },
    };

    #[test]
    fn shell_paths_are_consumed_once_without_requesting_data_on_release() {
        unsafe { OleInitialize(None).unwrap() };
        struct Apartment;
        impl Drop for Apartment {
            fn drop(&mut self) {
                unsafe { OleUninitialize() }
            }
        }
        let _apartment = Apartment;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("拖入.txt");
        std::fs::write(&path, b"").unwrap();
        let item: IShellItem =
            unsafe { SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).unwrap() };
        let data: IDataObject = unsafe { item.BindToHandler(None, &BHID_DataObject).unwrap() };
        let (tx, mut rx) = unbounded_channel();
        let target: IDropTarget = Target {
            parent: unsafe { GetDesktopWindow() },
            tx,
            paths: RefCell::default(),
        }
        .into();
        let keys = MODIFIERKEYS_FLAGS::default();
        let mut effect = DROPEFFECT_COPY;
        let pt = POINTL { x: 12, y: 34 };
        unsafe {
            target.DragEnter(&data, keys, pt, &mut effect).unwrap();
            assert_eq!(rx.try_recv().unwrap().name, "tauri://drag-enter");
            target.DragLeave().unwrap();
            assert_eq!(rx.try_recv().unwrap().name, LEAVE);
            target.Drop(&data, keys, pt, &mut effect).unwrap();
            assert_eq!(effect, DROPEFFECT_NONE);
            assert!(rx.try_recv().is_err());

            effect = DROPEFFECT_COPY;
            target.DragEnter(&data, keys, pt, &mut effect).unwrap();
            let entered = rx.try_recv().unwrap().paths;
            assert_eq!(entered.len(), 1);
            // Explorer may normalize the casing of the temporary directory.
            assert_eq!(
                entered[0].canonicalize().unwrap(),
                path.canonicalize().unwrap()
            );
            target.DragOver(keys, pt, &mut effect).unwrap();
            assert_eq!(rx.try_recv().unwrap().name, "tauri://drag-over");
            // No source is available on release. Only the current enter can supply paths.
            target.Drop(None, keys, pt, &mut effect).unwrap();
            let event = rx.try_recv().unwrap();
            assert_eq!(effect, DROPEFFECT_COPY);
            assert_eq!(event.name, DROP);
            assert_eq!(event.paths, entered);
            target.Drop(&data, keys, pt, &mut effect).unwrap();
            assert_eq!(effect, DROPEFFECT_NONE);
            assert!(rx.try_recv().is_err());
        }
    }
}
