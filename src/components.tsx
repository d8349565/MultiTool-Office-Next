import { memo, useEffect, useMemo, useRef, type ReactNode, type HTMLAttributes, useLayoutEffect } from 'react';
import { Button, Tooltip } from '@fluentui/react-components';
import { X, FolderSimple, CaretRight, ArrowSquareOut, Copy, ArrowUp, FolderOpen, PencilSimple } from '@phosphor-icons/react';
import { useVirtualizer } from '@tanstack/react-virtual';
import type { Entry } from './types';
import { basename, samePath } from './domain';

export const IconButton = memo(function IconButton({label,children,onClick,disabled=false}:{label:string;children:ReactNode;onClick:()=>void;disabled?:boolean}) {
  return <Tooltip content={label} relationship="label"><Button appearance="subtle" size="small" icon={<>{children}</>} aria-label={label} onClick={onClick} disabled={disabled}/></Tooltip>;
});
export function Modal({title,children,onClose,wide=false,className=''}:{title:string;children:ReactNode;onClose:()=>void;wide?:boolean;className?:string}) {
  const ref=useRef<HTMLDialogElement>(null);
  useEffect(()=>{const d=ref.current!;d.showModal();return()=>d.close();},[]);
  return <dialog ref={ref} className={`modal ${wide?'wide':''} ${className}`} onCancel={e=>{e.preventDefault();onClose();}} aria-label={title} onClick={e=>{if(e.target===e.currentTarget)onClose();}}>
    <header><h2>{title}</h2><IconButton label="关闭" onClick={onClose}><X/></IconButton></header><div className="modal-body">{children}</div>
  </dialog>;
}
export function Empty({title,detail,action}:{title:string;detail?:string;action?:ReactNode}) {return <div className="empty"><FolderOpen size={32} weight="thin"/><strong>{title}</strong>{detail&&<p>{detail}</p>}{action}</div>;}
export function Skeleton(){return <div className="skeleton" aria-label="加载中">{[1,2,3,4].map(i=><div key={i}/>)}</div>;}

// Scroll position is keyed by parent. Ancestor panels stay mounted when descendants change.
export function DirectoryPanel({title,parent,items,selected,busy,error,filterText,onSelect,onEnter,onOpen,onCopy,onBack,className,dragProps,onRename}:{title:string;parent:string;items:Entry[];selected?:string;busy:boolean;error?:string;filterText?:string;onSelect:(e:Entry)=>void;onEnter?:(e:Entry)=>void;onOpen:(e:Entry)=>void;onCopy:(s:string)=>void;onRename:(e:Entry)=>void;onBack?:()=>void;className?:string;dragProps?:(entry:Entry)=>HTMLAttributes<HTMLDivElement>}) {
  const list=useRef<HTMLDivElement>(null), positions=useRef(new Map<string,number>()), interaction=useRef(false);
  const query=(filterText||'').trim().toLocaleLowerCase();
  const { matchingItems, visibleItems } = useMemo(() => {
    if (!query) return { matchingItems: items, visibleItems: items };
    const matching = items.filter(e => e.name.toLocaleLowerCase().includes(query));
    const visible = items.filter(e => e.name.toLocaleLowerCase().includes(query) || (!!selected && samePath(e.path, selected)));
    return { matchingItems: matching, visibleItems: visible };
  }, [items, query, selected]);
  const keptSelection=!!query&&visibleItems.length>matchingItems.length;
  const shouldVirtualize = visibleItems.length > 80;
  const virtual = useVirtualizer({
    count: shouldVirtualize ? visibleItems.length : 0,
    getScrollElement: () => list.current,
    getItemKey: index => visibleItems[index]?.path || index,
    estimateSize: () => 34,
    overscan: 10,
  });
  useLayoutEffect(()=>{interaction.current=false;},[parent,busy,query]);
  useLayoutEffect(()=>{if(!busy&&list.current){list.current.scrollTop=query?0:(positions.current.get(parent)||0);}},[busy,parent,items,query]);
  const selectedEntry=useMemo(()=>selected?items.find(e=>samePath(e.path,selected)):undefined,[items,selected]);

  const renderRow = (e: Entry, i: number, style?: React.CSSProperties) => {
    const isSelected = !!selected && samePath(selected, e.path);
    return <div role="option" aria-selected={isSelected} tabIndex={0} key={e.path} className={`directory-row ${isSelected?'selected':''}`} title={e.name}
      style={style}
      data-drop-directory={e.path} {...dragProps?.(e)} onClick={()=>onSelect(e)} onDoubleClick={()=>onEnter?onEnter(e):onCopy(e.name)} onContextMenu={event=>{event.preventDefault();onOpen(e);}}
      onKeyDown={event=>{if(event.key==='F2'&&!event.repeat&&!event.ctrlKey&&!event.altKey&&!event.metaKey&&!event.shiftKey){event.preventDefault();onRename(e);return;}if(event.key==='Enter'||event.key===' '){event.preventDefault();if(!event.repeat)(event.key==='Enter'&&onEnter?onEnter:onSelect)(e);}if(event.key==='ArrowDown'||event.key==='ArrowUp'){event.preventDefault();const nextIdx=Math.max(0,Math.min(visibleItems.length-1,i+(event.key==='ArrowDown'?1:-1)));if(shouldVirtualize){virtual.scrollToIndex(nextIdx,{align:'auto'});requestAnimationFrame(()=>{list.current?.querySelector<HTMLElement>(`[data-drop-directory="${CSS.escape(visibleItems[nextIdx].path)}"]`)?.focus();});}else{(list.current?.querySelectorAll<HTMLElement>('[role=option]')[nextIdx])?.focus();}}}}>
      <FolderSimple size={20} weight={isSelected?'fill':'regular'}/><span>{e.name}</span>{query&&!e.name.toLocaleLowerCase().includes(query)&&<small className="directory-kept-selection">已选</small>}<CaretRight size={14}/>
    </div>;
  };

  return <section className={`directory-panel panel ${className||''}`} aria-label={title} onContextMenu={event=>event.preventDefault()}>
    <div className="panel-head">
      <div className="directory-heading">
        <div className="panel-title">
          <h2 title={title}>{title}</h2>
          <span className="count" title={query?`匹配 ${matchingItems.length} 个，共 ${items.length} 个目录${keptSelection?'；另保留已选目录':''}`:undefined}>{query?`${matchingItems.length}/${items.length}`:items.length}</span>
        </div>
        {parent&&<div className="panel-parent" title={parent}>{basename(parent)}</div>}
      </div>
      <div className="panel-actions">
        {onBack&&<IconButton label="返回上级" onClick={onBack}><ArrowUp/></IconButton>}
        {selectedEntry&&<>
          <IconButton label="重命名所选目录（F2）" onClick={()=>onRename(selectedEntry)}><PencilSimple/></IconButton>
          <IconButton label="复制目录名称" onClick={()=>onCopy(selectedEntry.name)}><Copy/></IconButton>
          <IconButton label="打开所选目录" onClick={()=>onOpen(selectedEntry)}><ArrowSquareOut/></IconButton>
        </>}
      </div>
    </div>
    <div className="directory-list" ref={list} onWheel={()=>{interaction.current=true;}} onPointerDown={()=>{interaction.current=true;}} onKeyDown={()=>{interaction.current=true;}} onScroll={e=>{if(!busy&&!query&&interaction.current)positions.current.set(parent,e.currentTarget.scrollTop);}}
      role="listbox" aria-label={`${title}列表`} aria-description={onEnter&&!query?'单击查看文件，双击进入目录，右键打开目录，F2 重命名。':'单击浏览，右键打开目录，F2 重命名。'}>
      {!busy&&!error&&keptSelection&&!matchingItems.length&&<p className="directory-filter-empty">没有匹配目录，已保留当前选择</p>}
      {busy&&!items.length?<Skeleton/>:error?<div className="inline-error">{error}</div>:!items.length?<Empty title={parent?'没有子文件夹':'等待选择'} detail={parent?'文件会显示在下方':'从前一级目录继续'}/>:!visibleItems.length?<Empty title="没有匹配的文件夹" detail="按 Esc 清除目录筛选"/>:shouldVirtualize?(
        <div style={{height:virtual.getTotalSize(),position:'relative'}}>
          {virtual.getVirtualItems().map(v=>renderRow(visibleItems[v.index],v.index,{position:'absolute',top:0,left:0,width:'100%',transform:`translateY(${v.start}px)`}))}
        </div>
      ):visibleItems.map((e,i)=>renderRow(e,i))}
    </div>
    {onEnter&&items.length>0&&<div className="panel-foot">{query?'单击进入 · Esc 清除筛选':'单击查看文件 · 双击进入'}</div>}
  </section>;
}

export const MemoDirectoryPanel = memo(DirectoryPanel);

export const Splitter = memo(function Splitter({axis,container,variable,min,max,minPixels,previousVariable,nextVariable}:{axis:'x'|'y';container:React.RefObject<HTMLElement|null>;variable:string;min:number;max:number;minPixels?:[number,number];previousVariable?:string;nextVariable?:string}) {
  const latest = useRef<number | null>(null);
  function persist(value: number) {
    try{localStorage.setItem(`office-${variable}`,`${value}%`);}catch{/* Resizing works when preference storage is unavailable. */}
  }
  function apply(value:number, save=false){
    const el=container.current;if(!el)return;let low=min,high=max;
    if(minPixels){const rect=el.getBoundingClientRect(),size=axis==='x'?rect.width:rect.height;if(!size)return;const before=previousVariable?parseFloat(el.style.getPropertyValue(previousVariable)):0,after=nextVariable?parseFloat(el.style.getPropertyValue(nextVariable)):100;low=Math.max(low,before+(minPixels[0]+(previousVariable?10:0))/size*100);high=Math.min(high,after-(minPixels[1]+10)/size*100);}
    const next=Math.max(low,Math.min(high,value));
    latest.current = next;
    el.style.setProperty(variable,`${next}%`);
    if (save) persist(next);
  }
  function update(client:number){const el=container.current;if(!el)return;const rect=el.getBoundingClientRect();apply((client-(axis==='x'?rect.left:rect.top))/(axis==='x'?rect.width:rect.height)*100,false);}
  return <div className={`splitter ${axis} ${variable.slice(2)}`} role="separator" aria-label="调整面板大小" aria-orientation={axis==='x'?'vertical':'horizontal'} tabIndex={0}
    onPointerDown={e=>{e.currentTarget.setPointerCapture(e.pointerId);e.currentTarget.dataset.drag='true';}}
    onPointerMove={e=>{if(e.currentTarget.dataset.drag==='true')update(axis==='x'?e.clientX:e.clientY);}}
    onPointerUp={e=>{e.currentTarget.dataset.drag='false';if(latest.current!==null){persist(latest.current);latest.current=null;}if(e.currentTarget.hasPointerCapture(e.pointerId))e.currentTarget.releasePointerCapture(e.pointerId);}}
    onPointerCancel={e=>{e.currentTarget.dataset.drag='false';if(latest.current!==null){persist(latest.current);latest.current=null;}}}
    onKeyDown={e=>{if(!['ArrowLeft','ArrowRight','ArrowUp','ArrowDown'].includes(e.key))return;e.preventDefault();const el=container.current;if(el){const value=parseFloat(el.style.getPropertyValue(variable))||50;apply(value+(['ArrowLeft','ArrowUp'].includes(e.key)?-2:2),true);}}}/>
});
