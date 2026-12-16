import { useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Star, Flag, FolderOpen, Copy, Search, Sparkles, RefreshCw, Settings2, Plus, Check, X, ChevronLeft, ChevronRight, LoaderCircle, FolderKanban, ChevronDown } from "lucide-react";
import { api, type LocalFile, type Tag, size, date, statusNames, message } from "./api";
import { t as ui, tf } from "./i18n";
import { Preview, cachedThumbnail, previewKey } from "./preview";
import { TagPicker } from "./components";
import { TagSource } from "./TagSource";
import type { Draft } from "./notes";
import { projectApi } from "./projects";
import type { OcrDocument } from "./ocr";
import "./annotation-notebook.css";

type State = { version: number; organized: boolean | null; effectiveOrganized: boolean; attention: boolean };
type Membership = { id: string; name: string; state: string; version: number; memberVersion: number | null };
export type NotebookProps = {
 file: LocalFile; tags: Tag[]; draft?: Draft; busy: boolean;
 onNote: (value: string) => void; onFlush: () => void; onTag: (tag: Tag, add: boolean) => void; onCreateTag: (name: string) => void;
 onConfirmAI: (tag: Tag) => void; onAnalyze: () => void; onCancelAI: () => void; onConfigureAI: () => void;
 onFavorite: () => void; onReveal: () => void; onCopy: () => void; onReloadNote: () => void;
 onNavigate: (direction: number) => void; previousAvailable: boolean; nextAvailable: boolean;
 onRefresh?: () => Promise<void>; onNotice?: (text: string, error?: boolean) => void;
 expanded: boolean; onExpanded: (open: boolean) => void;
};

/** Image colors are document data, never application theme colors. */
export function extractPalette(pixels: Uint8ClampedArray): string[] {
 const bins = new Map<string, { n: number; r: number; g: number; b: number }>();
 for (let i=0;i<pixels.length;i+=4) { if(pixels[i+3]<128) continue; const [r,g,b]=[pixels[i],pixels[i+1],pixels[i+2]],key=`${r>>5},${g>>5},${b>>5}`,v=bins.get(key)||{n:0,r:0,g:0,b:0};v.n++;v.r+=r;v.g+=g;v.b+=b;bins.set(key,v); }
 const chosen: number[][]=[];
 for (const v of [...bins.values()].sort((a,b)=>b.n-a.n)) {const rgb=[v.r/v.n,v.g/v.n,v.b/v.n].map(Math.round);if(chosen.every(c=>c.reduce((n,x,i)=>n+(x-rgb[i])**2,0)>1600))chosen.push(rgb);if(chosen.length===4)break;}
 return chosen.map(rgb=>'#'+rgb.map(n=>n.toString(16).padStart(2,'0')).join('').toUpperCase());
}
function usePalette(file: LocalFile) {
 const [colors,setColors]=useState<string[]>([]);
 useEffect(()=>{let alive=true;setColors([]);if(file.kind!=="image"||file.status!=="available")return;
  void (async()=>{try {let src=cachedThumbnail(file);if(!src){const p=await api<{kind:string;data?:string}>("preview",{id:file.id,large:false});if(p.kind!=="image"||!p.data)return;src='data:image/png;base64,'+p.data;}
   const img=new Image();img.src=src;await img.decode();if(!alive)return;const canvas=document.createElement('canvas');canvas.width=canvas.height=48;const c=canvas.getContext('2d');if(!c)return;c.drawImage(img,0,0,48,48);const palette=extractPalette(c.getImageData(0,0,48,48).data);if(alive)setColors(palette);
  }catch{/* Preview fallback remains available; never invent image colors. */}})();return()=>{alive=false;};
 },[previewKey(file)]);return colors;
}

export function AnnotationNotebook(p: NotebookProps) {
 const f=p.file, [state,setState]=useState<State>(),[projects,setProjects]=useState<Membership[]>([]),[projectOpen,setProjectOpen]=useState(false),[aiOpen,setAiOpen]=useState(false),[ocr,setOcr]=useState<string>(),[ocrError,setOcrError]=useState(''),[error,setError]=useState(''),[pending,setPending]=useState(false),[toast,setToast]=useState('');
 const body=useRef<HTMLDivElement>(null),projectRoot=useRef<HTMLDivElement>(null),dialog=useRef<HTMLDivElement>(null),note=useRef<HTMLTextAreaElement>(null),lock=useRef(false),alive=useRef(true),generation=useRef(0);
 const colors=usePalette(f),suggestions=f.tags.filter(t=>t.source==='ai'&&!t.ai?.confirmed),semantic=f.tags.filter(t=>t.source!=='folder'&&!suggestions.includes(t)),folders=f.tags.filter(t=>t.source==='folder'||t.captureSource);
 const busy=p.busy||pending,working=f.aiTask?.status==='queued'||f.aiTask?.status==='running';
 const load=async()=>{const request=++generation.current;const [s,links]=await Promise.all([api<State>('annotation.get',{id:f.id}),api<Membership[]>('annotation.projects',{id:f.id})]);if(alive.current&&request===generation.current){setState(s);setProjects(links);}};
 useEffect(()=>{alive.current=true;void load().catch(e=>{if(alive.current)setError(message(e));});return()=>{alive.current=false;};},[f.id,f.version,f.tags.map(t=>`${t.id}:${t.source}:${t.ai?.confirmed}`).join("|")]);
 useEffect(()=>{if(!toast)return;const timer=setTimeout(()=>setToast(''),2500);return()=>clearTimeout(timer);},[toast]);
 useEffect(()=>{if(!projectOpen)return;const close=(e:PointerEvent)=>{if(!projectRoot.current?.contains(e.target as Node))setProjectOpen(false);};document.addEventListener('pointerdown',close);return()=>document.removeEventListener('pointerdown',close);},[projectOpen]);
 useEffect(()=>{if(!aiOpen||ocr!==undefined||!['image','pdf'].includes(f.kind))return;let active=true;void api<OcrDocument>('ocr.document',{fileId:f.id}).then(d=>{if(active)setOcr(d.lines.map(x=>x.text).join('\n'));}).catch(e=>{if(active)setOcrError(message(e));});return()=>{active=false;};},[aiOpen,f.id]);
 useEffect(()=>{if(!p.expanded)return;const previous=document.activeElement as HTMLElement|null;dialog.current?.querySelector<HTMLButtonElement>('button')?.focus();const keys=(e:KeyboardEvent)=>{if(e.defaultPrevented)return;if(e.key==='Escape'){e.preventDefault();p.onExpanded(false);}if(e.key==='Tab'){const nodes=[...dialog.current!.querySelectorAll<HTMLElement>('button:not(:disabled),input:not(:disabled),textarea:not(:disabled),[tabindex="0"]')].filter(n=>n.getClientRects().length);const first=nodes[0],last=nodes.at(-1);if(e.shiftKey&&document.activeElement===first){e.preventDefault();last?.focus();}else if(!e.shiftKey&&document.activeElement===last){e.preventDefault();first?.focus();}}};document.addEventListener('keydown',keys);return()=>{document.removeEventListener('keydown',keys);previous?.focus();};},[p.expanded]);
 const transact=async(work:()=>Promise<unknown>)=>{if(lock.current||p.busy)return;lock.current=true;setPending(true);setError('');try{await work();await load();await p.onRefresh?.();}catch(e){if(alive.current){setError(message(e));void load().catch(()=>{});}}finally{lock.current=false;if(alive.current)setPending(false);}};
 const setFlag=(patch:Partial<Pick<State,'organized'|'attention'>>)=>{if(!state)return;void transact(async()=>{const next=await api<State>('annotation.put',{id:f.id,expectedVersion:state.version,...patch});if(alive.current)setState(next);});};
 const link=(project:Membership)=>void transact(()=>project.memberVersion?projectApi.removeMember({projectId:project.id,fileId:f.id,expectedVersion:project.version,expectedMemberVersion:project.memberVersion}):projectApi.putMember({projectId:project.id,fileId:f.id,expectedVersion:project.version,expectedMemberVersion:0,intent:'',state:'reference'}));
 const notify=(text:string)=>{if(p.onNotice)p.onNotice(text);else setToast(text);};
 const palette=colors.length>0&&<div className="notebook-palette" aria-label={ui('画面主色调')}>{colors.map(hex=><button key={hex} className="notebook-color" aria-label={tf('复制颜色{0}',hex)} data-tooltip={hex} style={{backgroundColor:hex}} onClick={()=>void navigator.clipboard.writeText(hex).then(()=>notify(tf('已复制颜色{0}',hex))).catch(e=>setError(message(e)))}/>)}</div>;
 const summary=suggestions.map(t=>t.ai?.reason).filter(Boolean).join(' · ') || (working?ui('AI 正在分析'):f.aiTask?.status==='failed'?ui('AI 分析失败，可重新识别'):f.aiTask?.status==='done'?ui('AI 标注已更新'):ui('AI 识别'));
 const icon=(label:string,action:()=>void,child:ReactNode,pressed?:boolean,disabled=busy)=><button className="icon-button" aria-label={label} data-tooltip={label} aria-pressed={pressed} disabled={disabled} onClick={action}>{child}</button>;
 const templateText = (prefix: string) => {
  const text = p.draft?.text || '';
  return text + (text && !text.endsWith('\n') ? '\n\n' : '') + prefix + '：\n';
 };
 const availableTemplates = [ui('记录用途'),ui('拆解灵感'),ui('下一步')].filter(prefix => !(p.draft?.text || '').split('\n').some(line => line.trim() === prefix + '：'));
 const pane=<section className="annotation-notebook" role="tabpanel" id="inspector-panel-annotation" aria-labelledby="inspector-tab-annotation" aria-label={ui('案头手札')}>
  {p.expanded&&<header className="notebook-expanded-heading"><strong>{ui('标注')}</strong>{icon(ui('收起手札'),()=>p.onExpanded(false),<X size={16}/>)}</header>}
  <div className="notebook-scroll" ref={body}>
   <div className="notebook-anchor">
    {!p.expanded&&<button className="notebook-thumb" aria-label={ui('展开手札预览')} onClick={()=>p.onExpanded(true)}><Preview file={f} compact/><span className="notebook-magnifier"><Search size={16}/></span></button>}
    <div className="notebook-file-copy">
     <div className="notebook-title"><h2 className="detail-filename" title={f.name}>{f.name}</h2><div className="detail-actions">{icon(ui('在文件夹中显示'),p.onReveal,<FolderOpen size={15}/>)}{icon(ui('复制文件路径'),p.onCopy,<Copy size={15}/>)}</div></div>
     <div className="detail-meta notebook-meta">{f.extension.toUpperCase()||f.kind.toUpperCase()} · {size(f.bytes)} · {date(f.modified)}</div>
     <div className="notebook-status"><span className="subtle">● {f.status==='available'?ui('本地可用'):statusNames[f.status]}</span>{!p.expanded&&palette}</div>
    </div>
   </div>
   <div className="notebook-ai-group">
    <div className="notebook-ai"><button className="notebook-ai-summary" aria-label={ui('展开识别摘要')} aria-expanded={aiOpen} title={summary} onClick={()=>setAiOpen(!aiOpen)}><Sparkles size={14}/><span>{summary}</span></button><div className="notebook-ai-tools">{working?icon(ui('取消识别'),p.onCancelAI,<X size={14}/>):null}{icon(ui('重新识别'),p.onAnalyze,<RefreshCw size={14} className={working?'spin':''}/>,undefined,busy||working)}{icon(ui('设置 AI 自动标注'),p.onConfigureAI,<Settings2 size={14}/>)}</div></div>
    {aiOpen&&<div className="notebook-ai-details"><p>{summary}</p>{f.aiTask?.error&&<p role="alert">{message(f.aiTask.error)}</p>}{ocr&&<><strong>{ui('OCR 原文')}</strong><pre>{ocr}</pre></>}{ocrError&&<p>{ocrError}</p>}</div>}
   </div>
   <div className="notebook-ownership"><span className="subtle">{ui('物理来源')}</span>{folders.map(t=><span className="editable-tag notebook-source" key={t.id}>{t.name}<TagSource tag={t}/></span>)}{projects.filter(x=>x.memberVersion).map(x=><span className="editable-tag notebook-source" key={x.id}><FolderKanban size={12}/>{x.name}</span>)}<div className="notebook-project-picker" ref={projectRoot} onKeyDown={e=>{if(e.key==='Escape'&&projectOpen){setProjectOpen(false);e.stopPropagation();}}}><button className="quiet-link" aria-haspopup="dialog" aria-expanded={projectOpen} onClick={()=>setProjectOpen(!projectOpen)}><Plus size={12}/>{ui('关联项目')}<ChevronDown size={12}/></button>{projectOpen&&<div role="dialog" aria-label={ui('关联项目')} className="notebook-project-menu glide-select-menu" style={{left: Math.min(0,(body.current?.getBoundingClientRect().right??0)-(projectRoot.current?.getBoundingClientRect().left??0)-228)}}><div className="notebook-project-options">{projects.length?projects.map(x=><label key={x.id}><input type="checkbox" checked={!!x.memberVersion} disabled={busy} onChange={()=>link(x)}/><span>{x.name}</span></label>):<span className="subtle">{ui('暂无项目，请先在左侧创建项目')}</span>}</div></div>}</div></div>
   <div className="notebook-tags"><div className="field-heading"><span>{ui('标签')}</span><span>{semantic.length}</span></div><div className="editable-tags">{semantic.map(t=><span className="editable-tag" key={t.id}><span>{t.name}</span><button disabled={busy} aria-label={tf('移除标签{0}',t.name)} onClick={()=>p.onTag(t,false)}><X size={12}/></button></span>)}<TagPicker inline tags={p.tags} appliedIds={f.tags.map(t=>t.id)} onPick={t=>p.onTag(t,true)} onCreate={p.onCreateTag} busy={busy}/></div>{suggestions.length>0&&<div className="notebook-suggestions"><span className="subtle">{ui('AI 建议：')}</span>{suggestions.map(t=><button className="editable-tag" disabled={busy} key={t.id} aria-label={tf('确认AI标签{0}',t.name)} onClick={()=>p.onConfirmAI(t)}><Sparkles size={12}/>{t.name}<Check size={12}/></button>)}</div>}</div>
   {p.draft&&<div className="notebook-note"><div className="field-heading"><label htmlFor="notebook-note">{ui('手记与备注')}</label><span className={p.draft.error?'error-label':''}>● {p.draft.saving?ui('保存中…'):p.draft.error?ui('保存失败'):p.draft.text!==p.draft.saved?ui('待保存'):ui('已保存')} · {ui('仅本机')}</span></div><textarea ref={note} id="notebook-note" className="note-input" placeholder={ui('为什么保存这份文件？记下用途、想法或下一步。')} value={p.draft.text} maxLength={20000} onChange={e=>p.onNote(e.target.value)} onBlur={p.onFlush}/>{availableTemplates.length>0&&<div className="notebook-templates">{availableTemplates.map(prefix=><button className="editable-tag" key={prefix} disabled={templateText(prefix).length>20000} onClick={()=>{p.onNote(templateText(prefix));requestAnimationFrame(()=>{note.current?.focus();note.current?.setSelectionRange(20000,20000);});}}><Plus size={12}/>{prefix}</button>)}</div>}{p.draft.error&&<div className="note-error" role="alert">{message(p.draft.error)}<button onClick={p.onFlush}>{ui('重试保存')}</button><button onClick={p.onReloadNote}>{ui('重新读取备注')}</button></div>}</div>}
   {error&&<div className="note-error" role="alert">{error}<button onClick={()=>void load().then(()=>p.onRefresh?.()).then(()=>setError('')).catch(e=>setError(message(e)))}>{ui('重试')}</button></div>}
  </div>

  {toast&&<span className="notebook-toast" role="status">{toast}</span>}
 </section>;
 return p.expanded?createPortal(<div className="modal-backdrop notebook-backdrop" onPointerDown={e=>{if(e.target===e.currentTarget)p.onExpanded(false);}}><div ref={dialog} className="modal notebook-dialog" role="dialog" aria-modal="true" aria-label={ui('双栏手札视图')}><div className="notebook-canvas"><div className="notebook-large"><Preview key={previewKey(f)} file={f} large/></div>{palette}</div>{pane}</div></div>,document.body):pane;
}
