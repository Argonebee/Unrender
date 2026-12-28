import {useRef, useState, type FormEvent} from "react";
import {createRoot} from "react-dom/client";
import benchmark from "../../benchmarks/results.json";
const measured=benchmark.title.filter(row=>row.concurrency===1);
function Markdown({text}:{text:string}){
 return <article>{text.split("\n").map((line,i)=>{
   const heading=/^(#{1,6}) (.+)/.exec(line);
   if(heading)return <h3 key={i}>{heading[2]}</h3>;
   return <p key={i}>{line}</p>
 })}</article>
}
import {Activity, ArrowRight, Box, Check, ChevronRight, Clock3, Code2, Database, Globe2, HardDrive, KeyRound, Layers, PanelLeft, Power, Route, Server, Square, Terminal} from "lucide-react";
import "./style.css";

type Attempt = {strategy:string; elapsed_ms:number; reason:string; candidates:{strategy:string;cost:number}[]}
type Report = {status:string;strategy:string;data:unknown;attempts:Attempt[];kind:string;revision:number;warnings:string[];errors:string[];
  metrics:{total_ms:number;requests:number;network_bytes:number;token_estimate:number;decoded_bytes:number;cache_hit:boolean;cpu_ms:number|null;peak_memory_bytes:number|null}};
type Caps = {origins:string[];chromium:boolean;version:string}
type Stats = {executions:number;hits:number;pool:{slots:number;idle_processes:number;idle_contexts:number;busy_slots:number}}
type Tab = 'Content'|'JSON'|'Actions'|'Changes'|'Screenshot';
const tabs:Tab[] = ["Content","JSON","Actions","Changes","Screenshot"];
const pretty = (data:unknown)=>typeof data==="string"?data:JSON.stringify(data,null,2);
const bytes = (n:number)=>n>=1048576?(n/1048576).toFixed(1)+" MiB":n>=1024?(n/1024).toFixed(1)+" KiB":n+" B";
const label = (s:string)=>s.replaceAll("_"," ");
function App(){
 const [token,setToken]=useState("");
 const [caps,setCaps]=useState<Caps>();
 const [url,setUrl]=useState("");
 const [mode,setMode]=useState("adaptive");
 const [goal,setGoal]=useState("extract_main_content");
 const [session,setSession]=useState("local");
 const [limit,setLimit]=useState(4000);
 const [page,setPage]=useState<Report>();
 const [stats,setStats]=useState<Stats>();
 const [error,setError]=useState("");
 const [busy,setBusy]=useState("");
 const [tab,setTab]=useState<Tab>("Content");
 const [extra,setExtra]=useState<unknown>();
 const [capture,setCapture]=useState<Report>();
 const controller=useRef<AbortController|null>(null);
 const report=tab==="Screenshot"?capture:
   (tab==="Actions"||tab==="Changes")&&capture?.revision?capture:page;
 const m=report?.metrics;
 function resetResult(){
    setPage(undefined);setCapture(undefined);setExtra(undefined);setTab("Content");setError("");
 }
 async function api(path:string,method="GET",body?:unknown){
   const result=await fetch(path,{method,signal:controller.current?.signal,headers:{Authorization:"Bearer "+token,"Content-Type":"application/json"},body:JSON.stringify(body)});
   if(!result.ok){const text=await result.text();try{const parsed=JSON.parse(text);throw Error(parsed.error||result.statusText)}catch(e){if(e instanceof SyntaxError)throw Error(text);throw e}}
   return result.json();
 }
 async function task(name:string,fn:()=>Promise<void>){
    if(controller.current)return;
    controller.current=new AbortController();
    setBusy(name);setError("");
    try{await fn();setStats(await api("/v1/metrics"))}
    catch(e){setError(controller.current.signal.aborted?"Request cancelled.":e instanceof Error?e.message:String(e))}
    finally{setBusy("");controller.current=null}
 }
 const sid="/v1/sessions/"+encodeURIComponent(session);
 function connect(e:FormEvent){
    e.preventDefault();
    void task("Connecting",async()=>{const c:Caps=await api("/v1/capabilities");setCaps(c);setUrl(c.origins[0]+"/")})
 }
 function execute(e:FormEvent){
    e.preventDefault();
    void task("Executing",async()=>{
      resetResult();
      const p:Report=await api("/v1/fetch","POST",{url,goal,session:session||null,execution:{mode},output:{max_tokens:limit}});
      setPage(p);
    })
 }
 function show(name:Tab){
    setTab(name);setExtra(undefined);setError("");
    if(["Actions","Changes","Screenshot"].includes(name)){
      const key={Actions:"actions",Changes:"diff",Screenshot:"screenshot"}[name as "Actions"|"Changes"|"Screenshot"];
      if(name==="Screenshot")setCapture(undefined);
      void task("Loading "+key,async()=>{
        const data=await api(sid+"/"+key);
        if(name==="Screenshot"){
          setCapture(data);
          setExtra(data.data?.png_base64);
        }else setExtra(data);
      })
    }
 }
 return <div className="shell">
   <header><div className="brand"><Layers size={24} strokeWidth={2.2}/>Unrender</div><span className="divider"/><span className="muted">Inspector</span>
   <div className="flex-1"/><span className="badge"><i/>{caps?"Connected":"Local only"}</span>{caps&&<button className="icon" aria-label="Disconnect" disabled={!!busy} onClick={()=>{resetResult();setCaps(undefined);setStats(undefined);setToken("");setUrl("");setSession("local");setMode("adaptive")}}><Power size={16}/></button>}</header>
   {!caps?<main className="login">
    <form className="card auth" onSubmit={connect}><div className="logo"><Terminal/></div><h1>Connect to Unrender</h1>
     <p>Enter your local server token to inspect requests and browser sessions. The token stays in this tab.</p>
     <label htmlFor="token">Access token</label>
     <div className="address"><KeyRound size={17}/><input id="token" disabled={!!busy} autoComplete="off" type="password" placeholder="UNRENDER_SERVER_TOKEN" value={token} onChange={e=>setToken(e.target.value)} required/></div>
     <button className="primary" disabled={!!busy}>{busy||"Connect"}<ArrowRight size={17}/></button>
     {error&&<div role="alert">{error}</div>}
    </form></main>:<main>
    <div className="topline"><div><h1>Request inspector</h1><p>Examine extracted content, resource use and backend decisions.</p></div>
     <span className="mono"><Server size={15}/> v{caps.version}</span></div>
    <form className="card controls" onSubmit={execute}>
      <div className="flex gap-3"><div className="address flex-1"><Globe2 size={17}/><input aria-label="Target URL" type="url" disabled={!!busy} required value={url} onChange={e=>setUrl(e.target.value)}/></div>
      {busy?<button type="button" onClick={()=>controller.current?.abort()}><Square size={13}/>Cancel</button>:<button className="primary">Run <ArrowRight size={16}/></button>}</div>
      <fieldset className="options" disabled={!!busy}>
      <label>Goal<select value={goal} onChange={e=>setGoal(e.target.value)}>{["extract_main_content","extract_text","extract_title","extract_links","extract_tables","extract_metadata","extract_structured_data","discover_actions"].map(g=><option key={g} value={g}>{label(g.replace("extract_",""))}</option>)}</select></label>
      <label>Backend<select value={mode} onChange={e=>setMode(e.target.value)}><option value="adaptive">Adaptive</option><option value="http_only">HTTP only</option>{caps.chromium&&<option value="chromium_only">Chromium</option>}</select></label>
      <label>Token budget<input type="number" min={1} max={16000} value={limit} onChange={e=>setLimit(+e.target.value)}/></label>
      <label>Session<input maxLength={128} placeholder="Ephemeral" value={session} onChange={e=>{setSession(e.target.value);resetResult()}}/></label>
      <button type="button" disabled={!session||!!busy} onClick={()=>void task("Closing",async()=>{await api(sid,"DELETE");resetResult()})}>Close session</button>
      </fieldset>
    </form>
    {error&&<div role="alert">{error}</div>}
    {!!report?.errors.length&&<div role="alert">{report.errors.join(" · ")}</div>}
    {!!report?.warnings.length&&<p role="status">{report.warnings.join(" · ")}</p>}
    <section className="summary">
      {[[Clock3,"Elapsed",m?m.total_ms.toFixed(1)+" ms":"—"],[Globe2,"Requests",m?.requests??"—"],[HardDrive,"Transferred",m?bytes(m.network_bytes):"—"],[Box,"Est. tokens",m?.token_estimate??"—"]].map(([Icon,title,value]:any)=><div key={title}><span><Icon size={16}/>{title}</span><strong>{value}</strong></div>)}
    </section>
    <div className="columns">
      <section className="card viewer"><nav>{tabs.map(t=><button className={t===tab?"active":""} key={t} disabled={!!busy||!page||(t==="Screenshot"&&!caps.chromium)||(!session&&!["Content","JSON"].includes(t))} onClick={()=>show(t)}>{t}</button>)}</nav>
       {busy?<div className="empty" role="status"><Activity size={28}/>{busy}…</div>:!page?<div className="empty"><PanelLeft size={30}/><b>Ready for a request</b><small>Choose a goal and run an allowed URL.</small></div>:tab==="Screenshot"&&typeof extra==="string"?<img src={"data:image/png;base64,"+extra} alt="Browser capture"/>:tab==="Content"&&typeof page.data==="string"?<Markdown text={page.data}/>:<pre>{pretty(tab==="Content"?page.data:tab==="JSON"?page:extra)}</pre>}
       {report&&<footer><span>{label(report.kind)}</span><span>{label(report.status)}{report.revision>0&&" · revision "+report.revision}</span></footer>}
      </section>
      <aside className="flex flex-col gap-4">
       <section className="card panel"><h2><Route size={17}/>Execution trace</h2>
       {report? report.attempts.map((a,i)=><div className="step" key={i}><div className="flex items-center gap-2"><Check size={15}/><b>{label(a.strategy)}</b><span className="flex-1"/><code>{a.elapsed_ms.toFixed(2)} ms</code></div><p>{a.reason}</p>
        <details><summary>Cost estimates</summary>{a.candidates.map(c=><div className="line" key={c.strategy}>{label(c.strategy)} <code>{c.cost.toFixed(3)}</code></div>)}</details></div>):<p>The trace will appear after execution.</p>}
       </section>
       <section className="card panel"><h2><Database size={17}/>Runtime</h2>
       <div className="line">Browser pool<code>{stats?.pool.idle_processes??0} idle · {stats?.pool.slots??0} {stats?.pool.slots===1?"slot":"slots"}</code></div>
       <div className="line">Cache hits<code>{stats?.hits??0} / {stats?.executions??0}</code></div>
       <div className="line">Engine peak RSS<code>{m?.peak_memory_bytes?bytes(m.peak_memory_bytes):"Unavailable"}</code></div>
       <div className="line">Browser CPU<code>{m?.cpu_ms!=null?m.cpu_ms+" ms":"Unavailable"}</code></div>
       <div className="line">Decoded / output<code>{m?.token_estimate&&m.decoded_bytes?(m.decoded_bytes/4/m.token_estimate).toFixed(2)+"×":"—"}</code></div>
       </section>
       <section className="card panel"><h2><Code2 size={17}/>Capabilities</h2>
        <p>HTTP · Semantic HTML · Embedded JSON{caps.chromium?" · Chromium":""}</p>
        {caps.origins.map(o=><div className="mono" key={o}><ChevronRight size={14}/>{o}</div>)}
       </section>
       <section className="card panel"><h2><Activity size={17}/>Benchmark snapshot</h2>
        <p>Single-request title medians from the bundled local report.</p>
        {measured.map(row=><div className="line" key={row.backend}>{label(row.backend)}<code>{row.p50_ms.toFixed(2)} ms</code></div>)}
       </section>
      </aside>
    </div>
   </main>}
 </div>
}
createRoot(document.getElementById("root")!).render(<App/>);
