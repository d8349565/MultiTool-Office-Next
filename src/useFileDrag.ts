import { useEffect, useRef, useState, type HTMLAttributes } from 'react';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import { api, desktop } from './api';
import { basename, cleanPath, samePath } from './domain';
import type { Entry, Status } from './types';

interface CopyResult {copied:number;renamed:number;skipped:number;firstError:string|null}

export function useFileDrag(onNotice:(message:string)=>void,onStart:()=>void,enabled:boolean,current:string,searching:boolean,onIndex:(status:Status)=>void){
  const origin=useRef<{path:string;x:number;y:number;pointer:number}|null>(null);
  const active=useRef(false),suppressClick=useRef<{path:string;until:number}|null>(null);
  const [hover,setHover]=useState(''),[copying,setCopying]=useState('');
  const pending=useRef(0);
  const completed=useRef<CopyResult & {destinations:Set<string>}>({copied:0,renamed:0,skipped:0,firstError:null,destinations:new Set()});
  const latest=useRef({enabled,current,searching,onNotice,onStart,onIndex});
  latest.current={enabled,current,searching,onNotice,onStart,onIndex};
  useEffect(()=>{
    if(!desktop)return;
    let disposed=false;
    const listen=getCurrentWebviewWindow().onDragDropEvent(({payload})=>{
      if(disposed)return;
      const {enabled,current,searching,onNotice,onStart,onIndex}=latest.current;
      if(!enabled||active.current||payload.type==='leave'||document.querySelector('dialog[open],[role="dialog"][aria-modal="true"]')){
        setHover('');return;
      }
      const {x,y}=payload.position;
      const target=document.elementFromPoint(x/window.devicePixelRatio,y/window.devicePixelRatio);
      if(!target?.closest('.workspace-page')){setHover('');return;}
      const folder=target.closest<HTMLElement>('[data-drop-directory]')?.dataset.dropDirectory;
      const destination=folder||current;
      const warning=!destination?'请先添加工作目录':searching&&!folder?'搜索结果涉及多个目录，请拖到具体文件夹':'';
      if(payload.type!=='drop'){
        setHover(warning||`松开后复制到 ${cleanPath(destination)||destination}`);return;
      }
      setHover('');
      const paths=payload.paths;
      const self=suppressClick.current;
      if(!paths.length||(self&&Date.now()<self.until&&paths.some(path=>samePath(path,self.path))))return;
      if(warning){onNotice(warning);return;}
      if(!pending.current)completed.current={copied:0,renamed:0,skipped:0,firstError:null,destinations:new Set()};
      const total=completed.current;
      total.destinations.add(destination);
      pending.current+=1;onStart();
      setCopying(pending.current>1?`正在复制 ${pending.current} 批文件…`:`正在复制 ${paths.length} 项到「${basename(destination)}」…`);
      void api<CopyResult>('copy_dropped_files',{paths,destination}).then(result=>{
        total.copied+=result.copied;total.renamed+=result.renamed;total.skipped+=result.skipped;
        total.firstError??=result.firstError;
        if(result.copied)void api<Status>('index_status').then(onIndex).catch(()=>{ /* next poll will refresh */ });
      }).catch(error=>{
        total.skipped+=paths.length;total.firstError??=String(error);
      }).finally(()=>{
        pending.current-=1;setCopying(pending.current?`正在复制 ${pending.current} 批文件…`:'');
        if(pending.current)return;
        const parts=[`已复制 ${total.copied} 个文件`+(total.destinations.size===1?`到「${basename(destination)}」`:'')];
        if(total.renamed)parts.push(`${total.renamed} 个同名文件已加序号`);
        if(total.skipped)parts.push(`跳过 ${total.skipped} 项（${total.firstError}）`);
        onNotice(parts.join('，'));
      });
    });
    void listen.catch(error=>{if(!disposed)latest.current.onNotice(String(error));});
    return()=>{disposed=true;void listen.then(stop=>stop()).catch(()=>{});};
  },[]);
  const dragProps=(entry:Entry):HTMLAttributes<HTMLDivElement>=>({
    draggable:false,
    onPointerDownCapture:event=>{
      if(desktop&&event.button===0&&!event.ctrlKey&&!event.altKey&&!active.current)origin.current={path:entry.path,x:event.clientX,y:event.clientY,pointer:event.pointerId};
    },
    onPointerMoveCapture:event=>{
      const start=origin.current;
      if(!start||start.path!==entry.path||start.pointer!==event.pointerId)return;
      if(!(event.buttons&1)){origin.current=null;return;}
      if(Math.hypot(event.clientX-start.x,event.clientY-start.y)<8)return;
      origin.current=null;active.current=true;event.preventDefault();onStart();
      suppressClick.current={path:entry.path,until:Infinity};
      void api<{status:string}>('drag_file',{path:entry.path}).catch(error=>onNotice(String(error))).finally(()=>{
        active.current=false;suppressClick.current={path:entry.path,until:Date.now()+300};
      });
    },
    onPointerUpCapture:()=>{origin.current=null;},
    onPointerCancel:()=>{origin.current=null;},
    onClickCapture:event=>{
      if(suppressClick.current?.path===entry.path&&Date.now()<suppressClick.current.until){event.preventDefault();event.stopPropagation();}
    },
  });
  return {dragProps,dropHint:enabled?(hover||copying):''};
}
