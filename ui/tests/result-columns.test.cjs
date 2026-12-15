const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const source=fs.readFileSync(path.join(__dirname,'../result-columns.js'),'utf8');
function setup(){const ctx=vm.createContext({});vm.runInContext(source,ctx);return ctx.VeqSqlResultColumns;}
test('column layouts are per result and preserve original values and indexes, including duplicate names',()=>{
 const api=setup(),a={columns:['id','label','label'],rows:[[1,'A','B']]},b={columns:['id','label','label'],rows:[[2,'C','D']]},snapshot=JSON.stringify(a);
 api.configure(a,a,[2,0,1],[1]);assert.deepEqual([...api.indices(a)],[2,0]);assert.deepEqual([...api.indices(b)],[0,1,2]);assert.equal(JSON.stringify(a),snapshot);
 const comparison={};api.configure(a,comparison,[1,2,0],[0]);assert.deepEqual([...api.indices(a,comparison)],[1,2]);assert.deepEqual([...api.indices(a)],[2,0]);
});
test('invalid, duplicated, foreign and all-hidden columns cannot replace a valid layout',()=>{
 const api=setup(),r={columns:['a','b']};api.configure(r,r,[1,0],[]);
 for(const [order,hidden] of [[[0,0],[]],[[0],[]],[[0,2],[]],[[0,1],[2]],[[0,1],[0,1]]])assert.throws(()=>api.configure(r,r,order,hidden));
 assert.deepEqual([...api.indices(r)],[1,0]);
});
test('the entire selected row and its original column indexes survive a virtual-grid repaint',()=>{
 const app=fs.readFileSync(path.join(__dirname,'../app.js'),'utf8'),body={innerHTML:''},r={columns:['id','hide','body'],rows:[[{v:1},{v:'hidden'},{v:'long text'}]]};
 const table={isConnected:true,tHead:{offsetHeight:0},getBoundingClientRect:()=>({top:0})},wrap={scrollTop:0,clientHeight:26,getBoundingClientRect:()=>({top:0})};
 const ctx=vm.createContext({cell:(v,j)=>`<td data-col="${j}">${v.v}</td>`});
 vm.runInContext(`const GRID_ROW_HEIGHT=26,GRID_OVERSCAN=0;let gridFrame=0,gridActive;${app.slice(app.indexOf('function activeGridSelection('),app.indexOf('function updateCellOverflow('))}`,ctx);
 ctx.fixture={wrap,table,body,result:r,tab:{},resultIndex:0,columns:[2,0]};vm.runInContext('gridActive=fixture;selectGridAxis(fixture,"row",0,false);paintGridRows()',ctx);
 assert.match(body.innerHTML,/<tr data-row="0" class="grid-row-selected" aria-selected="true"><td class="rn">1<\/td><td data-col="2">long text<\/td><td data-col="0">1<\/td>/);
 assert.doesNotMatch(body.innerHTML,/hidden/);
 assert.deepEqual(r.columns,['id','hide','body']);
});

test("click selects cells, Ctrl selects multiple cells, and row numbers select rows", () => {
  const handlers=new Map();
  const result={columns:['a','b'],rows:[[1,2],[3,4],[5,6]]}, outcome={result,status:'ok',statement:'SELECT a,b FROM t'};
  const tab={outcomes:[outcome]}, grid={tab,result,resultIndex:0,columns:[0,1],table:{contains:()=>true}};
  const ctx=vm.createContext({gridActive:grid,curTab:()=>tab,runActivity:new Set(),hasForeignResults:()=>false,$:()=>({addEventListener:(type,fn)=>handlers.set(type,fn)}),paintGridRows(){}, showMenu(){},resultForSaving:()=>result,canFilterResult:()=>true});
  vm.runInContext(sourceAppSection('function activeGridSelection(', 'function gridWidths('),ctx);
  vm.runInContext(sourceAppSection('$("#gridWrap").addEventListener("click"', 'const evidence ='),ctx);
  function event(row,column,modifiers={},rowHeader=false) { return {...modifiers,preventDefault(){},target:{closest(selector){
    if(selector==='tr[data-row]') return {dataset:{row:String(row)}};
    if(selector==='td[data-col]' || selector==='[data-col]') return rowHeader ? null : {dataset:{col:String(column)}};
    if(selector==='td.rn') return rowHeader ? {} : null;
    return null;
  }}}; }
  handlers.get('click')(event(0,0));
  assert.equal(tab.gridSelection.cells.length,1); assert.equal(tab.gridSelection.cells[0].column,0); assert.equal(tab.gridSelection.rows,undefined);
  handlers.get('click')(event(1,1,{ctrlKey:true})); assert.equal(tab.gridSelection.cells.length,2);
  handlers.get('click')(event(0,0,{ctrlKey:true})); assert.equal(tab.gridSelection.cells.length,1);
  handlers.get('click')(event(2,0,{},true)); assert.equal(tab.gridSelection.rows.ranges[0].first,2); assert.equal(tab.gridSelection.cells.length,0);
  handlers.get('click')(event(0,1)); assert.equal(tab.gridSelection.rows,undefined); assert.equal(tab.gridSelection.cells[0].column,1);
});

function sourceAppSection(start, end) {
  const app = fs.readFileSync(path.join(__dirname, "../app.js"), "utf8");
  return app.slice(app.indexOf(start), app.indexOf(end, app.indexOf(start)));
}

test("shift-click ranges can combine rows and columns in their visual order", () => {
  const app = fs.readFileSync(path.join(__dirname, "../app.js"), "utf8");
  const grid = {tab:{}, resultIndex:1, result:{rows:[[],[],[],[]]}, columns:[2,0,3,1]};
  const ctx = vm.createContext({grid, paintGridRows(){}});
  vm.runInContext(app.slice(app.indexOf("function activeGridSelection("), app.indexOf("function gridWidths(")), ctx);
  ctx.selectGridAxis(grid, "column", 3, false);
  ctx.selectGridAxis(grid, "column", 2, true);
  ctx.selectGridAxis(grid, "row", 2, false);
  ctx.selectGridAxis(grid, "row", 0, true);
  const selected = ctx.selectedGridBounds(grid, null, null);
  assert.equal(selected.ranges[0].first, 0);
  assert.equal(selected.ranges[0].end, 3);
  assert.deepEqual(Array.from(selected.columns), [2,0,3]);
  grid.columns = [3,2,1];
  assert.deepEqual(Array.from(ctx.selectedGridBounds(grid, null, null).columns), [3,2]);
});

test("a second click clears the lone selected column and keeps the row selection", () => {
  const grid = {tab:{}, resultIndex:0, result:{rows:[[],[]]}, columns:[0,1]};
  const ctx = vm.createContext({grid, paintGridRows(){}});
  vm.runInContext(sourceAppSection("function activeGridSelection(", "function gridWidths("), ctx);
  ctx.selectGridAxis(grid, "row", 1, false);
  ctx.selectGridAxis(grid, "column", 0, false);
  ctx.selectGridAxis(grid, "column", 0, false);
  assert.deepEqual(Array.from(grid.tab.gridSelection.columnRange.columns), []);
  assert.equal(grid.tab.gridSelection.rows.ranges[0].first, 1);
  assert.deepEqual(Array.from(ctx.selectedGridBounds(grid,1,null).columns), [0,1]);
});

test("modifier selection preserves disjoint rows and columns and can remove an item", () => {
  const grid = {tab:{}, resultIndex:0, result:{rows:[[],[],[],[],[]]}, columns:[2,0,3,1]};
  const ctx = vm.createContext({grid, paintGridRows(){}});
  vm.runInContext(sourceAppSection("function activeGridSelection(", "function gridWidths("), ctx);
  ctx.selectGridAxis(grid, "row", 0, false);
  ctx.selectGridAxis(grid, "row", 3, false, true);
  ctx.selectGridAxis(grid, "row", 4, true, true);
  ctx.selectGridAxis(grid, "row", 3, false, true);
  ctx.selectGridAxis(grid, "column", 1, false);
  ctx.selectGridAxis(grid, "column", 2, false, true);
  ctx.selectGridAxis(grid, "column", 3, false, true);
  ctx.selectGridAxis(grid, "column", 3, false, true);
  const bounds = ctx.selectedGridBounds(grid, null, null);
  assert.deepEqual(Array.from(bounds.ranges, ({first,end})=>[first,end]), [[0,1],[4,5]]);
  assert.deepEqual(Array.from(bounds.columns), [2,1]);
});

test('dragging a column header reorders visible columns and preserves original data', () => {
  const listeners = new Map();
  const window = {
    addEventListener: (type, fn) => listeners.set(type, fn),
    removeEventListener: type => listeners.delete(type),
  };
  const header = (col) => ({
    dataset: { col: String(col) }, isConnected: true,
    classList: { add() {}, remove() {} },
    getBoundingClientRect: () => ({ left: 100, width: 100 }),
    addEventListener() {}, removeEventListener() {},
  });
  const first = header(0), last = header(2);
  const document = { elementFromPoint: () => ({ closest: () => last }) };
  const ctx = vm.createContext({ window, document, setTimeout });
  vm.runInContext(source, ctx);
  const api = ctx.VeqSqlResultColumns;
  const result = { columns: ['id', 'hide', 'body'], rows: [[1, 'hidden', 'text']] };
  const table = { tHead: { querySelectorAll: () => [first, last], contains: node => node === last } };
  let redraws = 0;
  api.configure(result, result, [0, 1, 2], [1]);
  api.bindHeader(table, result, result, () => redraws++);
  first.onpointerdown({ button: 0, isPrimary: true, pointerId: 1, clientX: 10, clientY: 0 });
  listeners.get('pointermove')({ pointerId: 1, clientX: 180, clientY: 0, preventDefault() {} });
  listeners.get('pointerup')({ pointerId: 1, type: 'pointerup' });
  assert.deepEqual([...api.indices(result)], [2, 0]);
  assert.deepEqual(result.rows[0], [1, 'hidden', 'text']);
  assert.equal(redraws, 1);
  assert.equal(listeners.size, 0);
});


test('selected cells remain individually highlighted after virtual grid repaint',()=>{
 const app=fs.readFileSync(path.join(__dirname,'../app.js'),'utf8'),body={innerHTML:''};
 const r={columns:['a','b'],rows:[[{v:'x'},{v:'y'}],[{v:'z'},{v:'w'}]]};
 const table={isConnected:true,tHead:{offsetHeight:0},getBoundingClientRect:()=>({top:0})},wrap={scrollTop:0,clientHeight:52,getBoundingClientRect:()=>({top:0})};
 const ctx=vm.createContext({cell:(v,j)=>`<td data-col="${j}">${v.v}</td>`});
 vm.runInContext(`const GRID_ROW_HEIGHT=26,GRID_OVERSCAN=0;let gridFrame=0,gridActive;${app.slice(app.indexOf('function activeGridSelection('),app.indexOf('function updateCellOverflow('))}`,ctx);
 ctx.fixture={wrap,table,body,result:r,tab:{},resultIndex:0,columns:[0,1]};
 vm.runInContext('gridActive=fixture;selectGridCell(fixture,0,0);selectGridCell(fixture,1,1,true);paintGridRows()',ctx);
 assert.equal((body.innerHTML.match(/grid-cell-selected/g)||[]).length,2); assert.doesNotMatch(body.innerHTML,/grid-row-selected/);
});
