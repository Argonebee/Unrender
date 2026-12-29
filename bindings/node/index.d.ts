export interface Options {
  mode?: string;
  fallback?: 'chromium' | null;
  headless?: boolean;
  executable?: string;
}
export interface RequestOptions {
  signal?: AbortSignal;
  goal?: string;
  selector?: string;
  schema?: Record<string,unknown>;
  value?: string;
  session?: string;
  revision?: number;
  execution?: {mode?:string; browser_allowed?:boolean; javascript_allowed?:boolean;
    timeout_ms?:number; max_requests?:number; max_response_bytes?:number;
    max_memory_bytes?:number; allowed_actions?:string[]; min_completeness?:number};
  output?: {format?:string; compression?:string; max_tokens?:number};
  full_page?: boolean;
}
export type SemanticNode = {id:string; role:string; text:string; target:string|null; attributes:Record<string,string>};
export type Metrics = {total_ms:number; requests:number; network_bytes:number; token_estimate:number; browser_reused:boolean; browser_fallbacks:number; cache_hit:boolean};
export interface Result {status:string; strategy:string; final_url:string; data:unknown; actions:SemanticNode[]; metrics:Metrics; errors:string[]; warnings:string[]; events:string[]; revision:number;}
export class Page {
  readonly result:Result;
  markdown():Promise<string>;
  actions():Promise<SemanticNode[]>;
  links():Promise<SemanticNode[]>;
  metrics():Promise<Metrics>;
  extract(options?:RequestOptions):Promise<Page>;
}
export class Browser {
  constructor(options?:Options);
  open(url:string,options?:RequestOptions):Promise<Page>;
  snapshot(id:string):Promise<Record<string,unknown>>;
  diff(id:string):Promise<Record<string,unknown>>;
  closeSession(id:string):Promise<void>;
  close():Promise<void>;
}
