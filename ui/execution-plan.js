"use strict";
// Normalize DB-supplied plans for display. Values are always rendered as text.
(() => {
  const MAX_NODES=500, MAX_DEPTH=48, MAX_TEXT=1000000;
  const collapsedPlans=new WeakMap();
  const names={sqlite:"SQLite",postgres:"PostgreSQL",mysql:"MySQL / MariaDB",mssql:"SQL Server",oracle:"Oracle",access:"Access"};
  const tr=(ja,en)=>{
    const lang=globalThis.document?.documentElement?.lang || 'ja';
    if(lang==='ja')return ja;
    const translated=typeof SafeSqlI18n === 'undefined' ? undefined : SafeSqlI18n.translateText(ja);
    return translated && (translated!==ja || SafeSqlI18n.hasLegacyText?.(ja)) ? translated : en;
  };
  const text=v=>v?.t==="Null"?"NULL":String(v?.v??"");
  const number=v=>{if(v==null||v==="")return null;const m=/^([\d,.]+)\s*([KMG])?$/i.exec(String(v).trim());return m?Number(m[1].replaceAll(",",""))*({K:1e3,M:1e6,G:1e9}[m[2]?.toUpperCase()]||1):null;};
  const decoded=s=>String(s||"").replace(/&(?:amp|lt|gt|quot|apos|#\d+|#x[\da-f]+);/gi,x=>({"&amp;":"&","&lt;":"<","&gt;":">","&quot;":'"',"&apos;":"'"}[x.toLowerCase()]??String.fromCodePoint(Math.min(0x10ffff,parseInt(x.slice(x[2]?.toLowerCase()==="x"?3:2,-1),x[2]?.toLowerCase()==="x"?16:10)))));
  const attrs=s=>Object.fromEntries(Array.from(s.matchAll(/([\w:]+)\s*=\s*"([^"]*)"/g),m=>[m[1],decoded(m[2])]));
  function parse(result,kind) {
    const model={kind,db:names[kind]||tr("DB（形式不明）","DB (unknown format)"),nodes:[],findings:[],raw:"",limited:!!result.truncated,actual:false,format:"unknown"};
    const columns=(result.columns||[]).map(x=>String(x).toLowerCase()), rows=result.rows||[];
    const get=(row,...keys)=>{for(const key of keys){const i=columns.indexOf(key);if(i>=0)return text(row[i]);}return "";};
    model.raw=rows.slice(0,500).map(row=>columns.length===1?text(row[0]):row.map((v,i)=>`${result.columns[i]}: ${text(v)}`).join("\n")).join("\n");
    if(model.raw.length>MAX_TEXT){model.raw=model.raw.slice(0,MAX_TEXT);model.limited=true;}
    if(rows.length>500||result.warnings?.some(w=>/trunc|切り詰|打ち切|欠落|置換|clip|unavailable/i.test(w)))model.limited=true;
    model.actual=/actual (?:time|rows)\s*=|ActualRows=|\bA-Rows\b/i.test(model.raw);
    function add(operation,object,depth,estimate,cost,detail="",actualRows=null) {
      if(model.nodes.length>=MAX_NODES||depth>MAX_DEPTH){model.limited=true;return null;}
      const node={operation:String(operation||""),object:String(object||""),depth:Math.max(0,depth||0),rows:number(estimate),cost:number(cost),detail:String(detail||""),actualRows:number(actualRows)};
      model.nodes.push(node);if(node.actualRows!==null)model.actual=true;return node;
    }
    let json;
    if(columns.length===1&&/^\s*[\[{]/.test(model.raw)&&!model.limited)try{json=JSON.parse(model.raw);}catch{}
    if(json && (kind==="postgres" || (Array.isArray(json)&&json[0]?.Plan))) {
      model.kind="postgres";model.db=names.postgres;model.format="postgres-json";
      const walk=(p,depth)=>{if(!p||depth>MAX_DEPTH||model.nodes.length>=MAX_NODES){model.limited=true;return;}
        if(!p["Node Type"])return;
        const details=["Index Name","Filter","Index Cond","Hash Cond","Merge Cond","Join Filter","Sort Key","Rows Removed by Filter","Actual Total Time"].filter(k=>p[k]!=null).map(k=>`${k}: ${Array.isArray(p[k])?p[k].join(", "):p[k]}`).join(" · ");
        const node=add(p["Node Type"],[p.Schema,p["Relation Name"]].filter(Boolean).join(".")||p["Index Name"],depth,p["Plan Rows"],p["Total Cost"],details,p["Actual Rows"]);
        if(node){node.startupCost=number(p["Startup Cost"]);node.width=number(p["Plan Width"]);}
        for(const child of p.Plans||[])walk(child,depth+1);
      };
      for(const root of Array.isArray(json)?json:[json])walk(root.Plan,0);
      try{model.raw=JSON.stringify(json,null,2).slice(0,MAX_TEXT);}catch{}
    } else if(json && kind==="mysql") {
      model.format="mysql-json";
      const walk=(p,depth)=>{if(!p||typeof p!=="object")return;if(depth>MAX_DEPTH||model.nodes.length>=MAX_NODES){model.limited=true;return;}
        if(p.table_name||p.access_type){add(p.access_type||"table",p.table_name,depth,p.rows_examined_per_scan??p.rows_produced_per_join,p.cost_info?.read_cost,[p.key&&`key: ${p.key}`,p.attached_condition&&`filter: ${p.attached_condition}`,p.using_temporary_table&&"Using temporary",p.using_filesort&&"Using filesort"].filter(Boolean).join(" · "));}
        else if(p.operation){add(p.operation,p.table_name,depth,p.estimated_rows,p.estimated_total_cost,"");}
        if(p.using_filesort)add("Sort","",depth,null,null,"Using filesort");
        if(p.using_temporary_table)add("Temporary table","",depth,null,null,"Using temporary");
        for(const [key,value] of Object.entries(p)){if(["cost_info","used_columns"].includes(key))continue;if(Array.isArray(value))for(const child of value)walk(child,depth+1);else if(value&&typeof value==="object")walk(value,depth+1);}
      };walk(json,0);try{model.raw=JSON.stringify(json,null,2).slice(0,MAX_TEXT);}catch{}
    } else if(/<(?:\w+:)?ShowPlanXML\b/i.test(model.raw) && !/<!DOCTYPE|<!ENTITY/i.test(model.raw)) {
      model.kind="mssql";model.db=names.mssql;model.format="showplan-xml";
      const stack=[];const tokens=/<\/?(?:[\w.-]+:)?(RelOp|Object|Warnings|SpillToTempDb|MemoryGrantWarning)\b[^>]*>/g;let m;
      while((m=tokens.exec(model.raw))){if(model.nodes.length>=MAX_NODES){model.limited=true;break;}
        const close=m[0].startsWith("</"),a=attrs(m[0]);
        if(m[1]==="RelOp") {if(close){stack.pop();continue;}const node=add(a.PhysicalOp||a.LogicalOp,"",stack.length,a.EstimateRows,a.EstimatedTotalSubtreeCost,a.LogicalOp);stack.push(node);if(m[0].endsWith("/>"))stack.pop();}
        else if(!close&&m[1]==="Object"&&stack.at(-1)){stack.at(-1).object=[a.Schema,a.Table,a.Index].filter(Boolean).join(".");}
        else if(!close&&m[1]!=="Object"){model.findings.push({key:"warning",title:tr("DBが警告を出しています","Database warning"),evidence:m[0].slice(0,500),meaning:tr("メモリや一時領域などの警告内容を確認してください。推定計画だけで実際の発生を断定しません。","Check the memory or temporary storage warning. An estimated plan does not prove it occurred."),actions:[tr("元のXMLのWarningsと実測情報を確認する。","Inspect Warnings in the original XML and actual measurements.")]});}
      }
    } else if(kind==="sqlite"&&columns.includes("detail")) {
      model.format="sqlite";const depths=new Map();
      for(const row of rows.slice(0,MAX_NODES)){const line=get(row,"detail"),parent=get(row,"parent"),id=get(row,"id"),depth=depths.has(parent)?depths.get(parent)+1:0;depths.set(id,depth);const node=add(line,"",depth,null,null);if(node&&id)Object.assign(node,{id,parent});}
    } else if(kind==="mysql"&&columns.includes("type")) {
      model.format="mysql-table";
      for(const row of rows.slice(0,MAX_NODES))add(get(row,"type"),get(row,"table"),0,get(row,"rows"),null,[get(row,"key")&&`key: ${get(row,"key")}`,get(row,"extra"),get(row,"filtered")&&`filtered: ${get(row,"filtered")}%`].filter(Boolean).join(" · "));
    } else if(kind==="oracle"&&columns.includes("operation")) {
      model.format="oracle-table";const depths=new Map();
      for(const row of rows.slice(0,MAX_NODES)){const id=get(row,"id"),parent=get(row,"parent_id"),depth=depths.has(parent)?depths.get(parent)+1:0;depths.set(id,depth);const node=add([get(row,"operation"),get(row,"options")].filter(Boolean).join(" "),[get(row,"object_owner"),get(row,"object_name")].filter(Boolean).join("."),depth,get(row,"cardinality"),get(row,"cost"),[get(row,"access_predicates"),get(row,"filter_predicates")].filter(Boolean).join(" · "));if(node&&id)Object.assign(node,{id,parent});}
    } else {
      const lines=model.raw.split(/\r?\n/);
      let previous;
      const oracleIds=new Map();
      for(const line of lines){const m=/^(\s*)(?:->\s*)?(.+?)\s+\(cost=([\d.]+)\.\.([\d.]+)\s+rows=(\d+)(?:\s+width=(\d+))?/.exec(line);
        if(m){model.format="postgres-text";previous=add(m[2],"",Math.floor(m[1].length/2),m[5],m[4]);if(previous){previous.startupCost=number(m[3]);previous.width=number(m[6]);}continue;}
        if(previous&&/^\s+(?:Filter|Index Cond|Hash Cond|Merge Cond|Join Filter|Sort Key|Group Key|Recheck Cond):/.test(line)){
          previous.detail=[previous.detail,line.trim()].filter(Boolean).join(" · ");continue;
        }
        const cells=line.split("|");
        if(cells.length>=5&&/^\s*\*?\s*\d+\s*$/.test(cells[1])){model.kind="oracle";model.db=names.oracle;model.format="oracle-text";const raw=cells[2],indent=raw.length-raw.trimStart().length;const node=add(raw.trim(),cells[3].trim(),Math.max(0,indent-1),cells[4].trim(),cells[6]?.trim().split(/\s/)[0]);if(node)oracleIds.set(cells[1].replace(/\D/g,""),node);}
        const predicate=model.format==="oracle-text"&&/^\s*(\d+)\s+-\s+((?:access|filter)\(.+)$/.exec(line);
        if(predicate&&oracleIds.has(predicate[1])){const node=oracleIds.get(predicate[1]);node.detail=[node.detail,predicate[2]].filter(Boolean).join(" · ");}
      }
    }
    const found=new Set();
    for(const node of model.nodes){const op=node.operation,details=node.detail;
      const full=/\b(?:Seq Scan|Table Scan|TABLE ACCESS FULL|ALL)\b/i.test(op)||(/^SCAN\s/i.test(op)&&!/\bUSING\b/i.test(op));
      const indexFull=/^(?:index|Index Scan|Index Only Scan|INDEX FULL SCAN|INDEX FAST FULL SCAN)$/i.test(op);
      const sort=/\b(?:Sort|TEMP B-TREE|Temporary table)\b/i.test(op)||/Using (?:filesort|temporary)/i.test(details);
      const loop=/\bNested Loop/i.test(op);
      for(const [key,yes] of [["scan",full],["sort",sort],["index-full",indexFull],["loop",loop]]){
        if(!yes||found.has(key))continue;found.add(key);
        const content={
          scan:[tr("全体走査を確認","Review the full scan"),tr("表全体を確認する処理です。小さい表や大量の行を返す検索では適切な場合もあります。","The table is scanned. This can be appropriate for small tables or queries returning many rows."),[tr("WHERE条件と既存インデックスを確認する。","Check WHERE filters and existing indexes."),tr("列に関数や型変換を掛けていないか、必要な行だけ取得しているか確認する。","Check functions or casts on filtered columns and whether all returned rows are needed.")]],
          sort:[tr("並べ替え・一時領域の処理","Sorting or temporary storage"),tr("並べ替え・集計などに追加処理があります。外部ソートやディスク不足が発生したとは断定できません。","Sorting or grouping adds work. This alone does not prove a disk spill or a storage problem."),[tr("ORDER BY／GROUP BYと絞り込み後の行数、対応するインデックスを確認する。","Review ORDER BY / GROUP BY, row counts after filtering, and matching indexes.")]],
          "index-full":[tr("インデックス走査を確認","Review the index scan"),tr("インデックスを使っていますが、範囲や多くの項目を読むことがあります。インデックス使用だけで高速とは判断できません。","An index is used, but it may still read many entries. Index use alone does not establish good performance."),[tr("推定行数と条件に合う索引の先頭列を確認する。","Check estimated rows and the leading columns of the index.")]],
          loop:[tr("繰り返し結合を確認","Review the nested-loop join"),tr("片側の行ごとにもう片側を検索する結合です。少数行なら効率的ですが、件数が多いと負荷が増える場合があります。","The inner side is searched for each outer row. This is efficient for small inputs but can become expensive for large inputs."),[tr("外側の行数と、内側の結合キーのインデックスを確認する。","Check the outer row count and indexes on the inner join keys.")]]
        }[key];model.findings.push({key,title:content[0],meaning:content[1],actions:content[2],evidence:[op,node.object,node.rows!=null?`rows=${node.rows}`:"",details].filter(Boolean).join(" · ")});
      }
    }
    if(model.nodes.length>=MAX_NODES)model.limited=true;
    return model;
  }
  function indexDraft(model,sql) {
    if(model.limited||!model.findings.some(f=>f.key==="scan")||!['postgres','mysql','mssql','oracle'].includes(model.kind))return null;
    sql=String(sql||"").replace(/^(?:\s|--[^\n]*(?:\n|$)|\/\*[\s\S]*?\*\/)+/,"");
    const m=/^\s*SELECT\s+(?:\*|[a-z_][\w$]*(?:\s*,\s*[a-z_][\w$]*)*)\s+FROM\s+([a-z_][\w$]*(?:\.[a-z_][\w$]*)?)\s+WHERE\s+([a-z_][\w$]*)\s*=\s*(?::[a-z_][\w$]*|\$\d+|@p\d+|\?|-?\d+|'[^'\r\n]*')\s*;?\s*$/i.exec(sql||"");
    if(!m)return null;const parts=m[1].split('.'),table=parts.at(-1),column=m[2];
    const scanned=model.nodes.some(n=>/Seq Scan|Table Scan|TABLE ACCESS FULL|^ALL$/i.test(n.operation)&&n.object.replaceAll(/[\[\]"]/g,'').split('.').some(p=>p.toLowerCase()===table.toLowerCase()));if(!scanned)return null;
    const q=input=>{const x=model.kind==='oracle'?input.toUpperCase():model.kind==='postgres'?input.toLowerCase():input;return model.kind==='mysql'?'`'+x.replaceAll('`','``')+'`':model.kind==='mssql'?'['+x.replaceAll(']',']]')+']':'"'+x.replaceAll('"','""')+'"';};
    const name=('idx_'+table+'_'+column).slice(0,model.kind==='oracle'?30:60);
    return `CREATE INDEX ${q(name)} ON ${parts.map(q).join('.')} (${q(column)});`;
  }
  function operationTitle(operation) {
    const rules=[[/\b(?:Seq Scan|Table Scan|TABLE ACCESS FULL|ALL)\b|^SCAN\s/i,"表全体を読む","Read the whole table"],
      [/Index Only Scan|COVERING INDEX|INDEX FAST FULL SCAN/i,"インデックスだけから読む","Read from the index only"],
      [/Index Seek|Index Scan|INDEX (?:RANGE|UNIQUE|FULL) SCAN|^SEARCH\s|^(?:ref|eq_ref|range|index)$/i,"インデックスで行を探す","Find rows through an index"],
      [/Hash Join|HASH JOIN/i,"ハッシュ方式で結合","Join using a hash table"],
      [/Nested Loop|NESTED LOOPS/i,"行ごとに検索して結合","Join by repeated lookups"],
      [/Merge Join|MERGE JOIN/i,"並んだ行を突き合わせて結合","Merge sorted rows"],
      [/Sort|TEMP B-TREE/i,"行を並べ替える","Sort rows"],
      [/Aggregate|GROUP BY/i,"行を集計する","Aggregate rows"],
      [/Limit|STOPKEY|^Top$/i,"取得する行数を制限","Limit returned rows"],
      [/Filter/i,"条件に合う行を残す","Keep matching rows"],
      [/SELECT STATEMENT|^Result$/i,"結果を返す","Return the result"]];
    // An index-backed SQLite scan is distinct from a table scan.
    if(/^SCAN\s/i.test(operation)&&/USING/i.test(operation))return tr("インデックスを走査する","Scan the index");
    const found=rules.find(([re])=>re.test(operation));return found?tr(found[1],found[2]):operation;
  }
  function append(parent,tag,textValue,cls) {const el=document.createElement(tag);if(textValue!=null)el.textContent=String(textValue);if(cls)el.className=cls;parent.append(el);return el;}
  function hierarchy(nodes) {
    const roots=[], stack=[], ids=new Map();
    nodes.forEach((node,index)=>{
      while(stack.length && stack.at(-1).node.depth>=node.depth)stack.pop();
      const parent=node.id===undefined?stack.at(-1):ids.get(node.parent);
      const branch={node,index,children:[]};
      (parent?.children||roots).push(branch);
      stack.push(branch);
      if(node.id!==undefined)ids.set(node.id,branch);
    });
    return roots;
  }
  function renderTree(flow, model, result) {
    const roots=hierarchy(model.nodes), branches=[];
    let collapsed=collapsedPlans.get(result);
    if(!collapsed){collapsed=new Set();collapsedPlans.set(result,collapsed);}
    const actions=append(flow,"div",null,"plan-tree-actions");
    const expand=append(actions,"button",tr("すべて展開","Expand all"),"soft");
    const collapse=append(actions,"button",tr("すべて折りたたむ","Collapse all"),"soft");
    expand.type=collapse.type="button";
    const scroller=append(flow,"div",null,"plan-tree-scroller");
    const draw=(container,items)=>{
      const list=append(container,"ul",null,"plan-tree-list");
      for(const {node,index,children} of items){
        const item=append(list,"li");
        const details=children.length?append(item,"details",null,"plan-tree-branch"):null;
        if(details){
          details.open=!collapsed.has(index);branches.push(details);
          details.ontoggle=()=>details.open?collapsed.delete(index):collapsed.add(index);
        }
        const row=append(details||item,details?"summary":"div",null,details?"plan-tree-row":"plan-tree-row plan-tree-leaf");
        row.title=operationTitle(node.operation);
        const fullScan=/\b(?:Seq Scan|Table Scan|TABLE ACCESS FULL|ALL)\b/i.test(node.operation)
          ||(/^SCAN\s/i.test(node.operation)&&!/\bUSING\b/i.test(node.operation));
        const operation=append(row,"strong",node.operation,fullScan?"plan-tree-scan":"");
        operation.dir="auto";
        operation.title=row.title;
        if(node.object)append(row,"span",node.object,"plan-tree-object").dir="auto";
        const estimate=[
          node.cost==null?"":`cost=${node.startupCost==null?"":node.startupCost+".."}${node.cost}`,
          node.rows==null?"":`rows=${node.rows}`,
          node.width==null?"":`width=${node.width}`,
          node.actualRows==null?"":`actual rows=${node.actualRows}`,
        ].filter(Boolean).join(" ");
        if(estimate)append(row,"span",`(${estimate})`,"plan-tree-estimates").dir="ltr";
        if(node.detail)append(row,"span",node.detail,"plan-tree-detail").dir="auto";
        if(details)draw(details,children);
      }
    };
    draw(scroller,roots);
    expand.disabled=collapse.disabled=!branches.length;
    expand.onclick=()=>branches.forEach(branch=>{branch.open=true;});
    collapse.onclick=()=>branches.forEach(branch=>{branch.open=false;});
  }
  function render(outcome,wrap,info,kind,sql,openDraft) {
    const model=parse(outcome.result,kind);wrap.classList.add('plan-view');const panel=append(wrap,'section',null,'execution-plan-panel plan-analysis');
    append(panel,'h3',`${model.db} · ${tr('実行計画','Execution plan')}`);
    append(panel,'p',model.actual?tr('実測値を含む計画です。元の計画の測定条件も確認してください。','This plan contains actual measurements. Check the measurement conditions in the original plan.'):tr('対象SQLを実行しない推定計画です。行数・コストはDBの見積もりで、コストはミリ秒ではありません。','Estimated plan without executing the target SQL. Rows and cost are database estimates; cost is not milliseconds.'),'hint');
    if(model.limited)append(panel,'p',tr('取得上限・警告、または解析上限があります。計画全体を確認できていません。','A retrieval warning or analysis limit applies. The complete plan has not been reviewed.'),'banner warn');
    const flow=append(panel,'section',null,'plan-flow');append(flow,'h4',tr('処理の流れ','Processing flow'));
    if(!model.nodes.length)append(flow,'p',tr('この形式の計画は構造を解析できませんでした。元の計画を確認してください。','This plan format could not be structured. Review the original plan.'));
    else renderTree(flow,model,outcome.result);
    const advice=append(panel,'section',null,'plan-findings');append(advice,'h4',tr('注意点と改善候補','Checks and improvement candidates'));
    if(!model.findings.length)append(advice,'p',model.nodes.length?tr('対応する確認ルールでは候補を見つけていません。高速・最適であることを保証する判定ではありません。','No candidates matched the available rules. This does not establish that the query is fast or optimal.'):tr('構造を解析できないため、改善の判定を行っていません。','No suggestions were evaluated because the structure was unavailable.'));
    for(const finding of model.findings.slice(0,12)){const card=append(advice,'article',null,'plan-finding');append(card,'h5',finding.title);append(card,'p',finding.meaning);append(card,'code',finding.evidence).dir='auto';const list=append(card,'ul');for(const action of finding.actions)append(list,'li',action);}
    const draft=indexDraft(model,sql);
    if(draft){const details=append(advice,'details');append(details,'summary',tr('インデックス追加の変更案（未検証）','Index change proposal (unverified)'));append(details,'p',tr('既存の同等インデックス、更新負荷、作成時のロックと空き容量を確認してください。自動では実行しません。適用前後の結果と実測を検証する必要があります。','Check for an equivalent index, write overhead, build locks, and free space. This is not executed automatically. Validate results and actual measurements before and after adoption.'));append(details,'pre',draft).dir='ltr';if(openDraft){const button=append(details,'button',tr('候補SQLを別タブに開く','Open proposal in a new tab'),'soft');button.type='button';button.onclick=()=>openDraft(tr('インデックス候補（未実行）','Index proposal (not executed)'),draft);}}
    const raw=append(panel,'details',null,'plan-original');append(raw,'summary',tr('DBが返した元の計画','Original plan returned by the database'));append(raw,'pre',model.raw).dir='ltr';
    info.textContent=`${model.db} · ${model.nodes.length} ${tr('処理','operations')} · ${tr('計画取得','Plan retrieval')} ${outcome.result.elapsed_ms??0} ms`;
    return {model,panel,advice};
  }
  function kindOf(config) {
    if(config?.kind!=="odbc")return config?.kind||"unknown";
    const value=config.odbc_conn_str||"";
    if(/(?:^|;)\s*(?:driver|safesql_mode)\s*=\s*\{?\s*(?:oracle\b|veqsql oracle direct\b)/i.test(value))return "oracle";
    return /(?:^|;)\s*driver\s*=\s*\{?\s*(?:microsoft access|veqsql access)/i.test(value)?"access":"odbc";
  }
  function isPlan(outcome) {
    if(outcome?.executionPlan || /^\s*(?:(?:--[^\n]*\n)|(?:\/\*[\s\S]*?\*\/)\s*)*EXPLAIN\b/i.test(outcome?.statement||""))return true;
    const r=outcome?.result;if(!r)return false;
    return r.columns?.some(c=>/^PLAN_TABLE_OUTPUT$/i.test(c))||r.columns?.length===1&&/^\s*<(?:\w+:)?ShowPlanXML\b/i.test(text(r.rows?.[0]?.[0]));
  }
  globalThis.VeqSqlExecutionPlan={parse,indexDraft,render,kindOf,isPlan,operationTitle};
})();
