import { useCallback, useEffect, useRef, useState, type PointerEvent } from 'react';
import { api } from './api';
import type { Entry } from './types';

export interface PreviewTarget { entry:Entry; pinned:boolean }

export function useFilePreview(enabled:boolean,scope:string,entries:Entry[]) {
  const [target,setTarget]=useState<PreviewTarget|null>(null);
  const current=useRef(target);current.current=target;
  const [continuous,setContinuous]=useState(false);
  const altOnly=useRef(false);
  const hovering=useRef<{entry:Entry;element:HTMLElement}|null>(null);
  const hoverTimer=useRef<ReturnType<typeof setTimeout>|null>(null);
  const request=useRef<string|null>(null);
  const origin=useRef<HTMLElement|null>(null);
  const clearTimer=useCallback(()=>{if(hoverTimer.current)clearTimeout(hoverTimer.current);hoverTimer.current=null;},[]);
  const leave=useCallback(()=>{hovering.current=null;clearTimer();},[clearTimer]);
  const close=useCallback(()=>{
    clearTimer();altOnly.current=false;setContinuous(false);current.current=null;setTarget(null);
    if(document.activeElement?.closest('.file-preview')&&origin.current?.isConnected)origin.current.focus({preventScroll:true});
    if(request.current){void api('cancel_file_preview',{requestId:request.current}).catch(()=>{});request.current=null;}
  },[clearTimer]);
  const show=useCallback((entry:Entry,element:HTMLElement,pinned:boolean)=>{
    clearTimer();origin.current=element;
    if(pinned){altOnly.current=false;setContinuous(false);}
    const next={entry,pinned};
    current.current=next;setTarget(next);
  },[clearTimer]);
  const schedule=useCallback(()=>{
    const item=hovering.current;
    if(!enabled||!item||current.current?.pinned||hoverTimer.current||current.current?.entry.path===item.entry.path)return;
    hoverTimer.current=setTimeout(()=>{hoverTimer.current=null;if(item.element.isConnected&&hovering.current?.entry.path===item.entry.path)show(item.entry,item.element,false);},120);
  },[enabled,show]);
  const toggle=useCallback(()=>{
    if(continuous){close();return;}
    if(!enabled)return;
    if(current.current?.pinned)close();
    setContinuous(true);
    schedule();
  },[continuous,enabled,close,schedule]);
  const hover=(entry:Entry,event:PointerEvent<HTMLElement>)=>{
    if(event.buttons){leave();return;}
    if(hovering.current?.entry.path!==entry.path)clearTimer();
    hovering.current={entry,element:event.currentTarget};
    if((continuous||altOnly.current)&&!event.ctrlKey&&!event.metaKey&&!event.shiftKey)schedule();
  };
  useEffect(()=>{close();hovering.current=null;},[enabled,scope,close]);
  useEffect(()=>{
    const active=current.current;if(!active)return;
    const entry=entries.find(item=>item.path===active.entry.path);
    if(!entry){close();return;}
    if(entry.modified!==active.entry.modified||entry.size!==active.entry.size)setTarget({...active,entry});
  },[entries,close]);
  useEffect(()=>{
    const down=(event:KeyboardEvent)=>{
      if(event.key==='Escape'){
        if(continuous||current.current)event.preventDefault();
        close();return;
      }
      if(event.key!=='Alt'){
        if(altOnly.current&&!continuous&&!current.current?.pinned)close();
        altOnly.current=false;
        return;
      }
      if(!enabled||event.repeat||event.defaultPrevented||event.isComposing||event.ctrlKey||event.metaKey||event.shiftKey||event.getModifierState('AltGraph'))return;
      if(document.querySelector('dialog[open],[aria-modal="true"]')||current.current?.pinned)return;
      if(!continuous&&!hovering.current&&event.target instanceof Element&&event.target.closest('textarea,select,[contenteditable="true"]'))return;
      altOnly.current=true;
      if(!continuous)schedule();
    };
    const up=(event:KeyboardEvent)=>{
      if(event.key!=='Alt'||!altOnly.current)return;
      altOnly.current=false;
      event.preventDefault();
      toggle();
    };
    const blur=()=>{altOnly.current=false;leave();if(!current.current?.pinned)close();};
    const outside=(event:globalThis.PointerEvent)=>{
      if(!(event.target instanceof Element)||event.target.closest('.file-preview,[data-preview-toggle]'))return;
      if(continuous&&event.target.closest('.file-row')&&!event.ctrlKey&&!event.shiftKey)return;
      leave();close();
    };
    const scroll=(event:Event)=>{if(event.target instanceof Element&&event.target.closest('.file-list'))leave();};
    window.addEventListener('keydown',down);window.addEventListener('keyup',up);window.addEventListener('blur',blur);window.addEventListener('pointerdown',outside);window.addEventListener('scroll',scroll,true);
    return()=>{window.removeEventListener('keydown',down);window.removeEventListener('keyup',up);window.removeEventListener('blur',blur);window.removeEventListener('pointerdown',outside);window.removeEventListener('scroll',scroll,true);};
  },[close,schedule,leave,continuous,toggle,enabled]);
  useEffect(()=>clearTimer,[clearTimer]);
  const pinPanel=useCallback(()=>{
    if(!current.current||current.current.pinned)return;
    clearTimer();altOnly.current=false;setContinuous(false);
    const next={...current.current,pinned:true};current.current=next;setTarget(next);
  },[clearTimer]);
  return {target,request,close,hover,leave,continuous,toggle,pin: (entry:Entry,element:HTMLElement)=>show(entry,element,true),pinPanel};
}
