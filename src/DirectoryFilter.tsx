import { useRef } from 'react';
import { FunnelSimple, X } from '@phosphor-icons/react';
import { IconButton } from './components';

export function DirectoryFilter({value,level,disabled,onChange,onEnter}:{value:string;level?:number;disabled:boolean;onChange:(value:string)=>void;onEnter:()=>boolean}) {
  const input=useRef<HTMLInputElement>(null);
  return <div className={`directory-filter ${value.trim()?'is-active':''}`}>
    <div className="filter-field">
      <FunnelSimple aria-hidden="true"/>
      <label htmlFor="directory-filter-input">{level===undefined?'目录筛选':`筛选第${level+1}级`}</label>
      <input id="directory-filter-input" ref={input} disabled={disabled} value={value} onChange={event=>onChange(event.target.value)}
        onFocus={event=>{if(level!==undefined)event.currentTarget.select();}}
        onKeyDown={event=>{
          if(event.key==='Enter'&&!event.repeat&&!event.nativeEvent.isComposing&&event.keyCode!==229&&!event.ctrlKey&&!event.altKey&&!event.metaKey&&!event.shiftKey){
            event.preventDefault();
            if(onEnter())event.currentTarget.select();
          }
        }}
        placeholder="输入目录名称…" aria-label="目录筛选" aria-describedby="directory-filter-hint" aria-keyshortcuts="Escape Enter"/>
      {value&&<kbd title="按 Esc 清除目录筛选">Esc</kbd>}
      <span className="directory-filter-clear">{value&&<IconButton label="清除目录筛选" disabled={disabled} onClick={()=>{onChange('');input.current?.focus();}}><X/></IconButton>}</span>
    </div>
    <span id="directory-filter-hint" className="sr-only">{level===undefined?'按名称筛选当前各级目录。':`仅筛选第${level+1}级目录。`}只有一个匹配项时按 Enter 进入。选中目录后显示全部子目录，按 Esc 清除筛选。</span>
  </div>;
}
