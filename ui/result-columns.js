"use strict";
// View-only column order. Source values and original column indexes are never rewritten.
(() => {
  const states = new WeakMap();
  const tr = (key) => SafeSqlI18n.translate(key);
  function state(result, owner = result) {
    let s = states.get(owner);
    if (!s || s.count !== result.columns.length) {
      s = {count:result.columns.length, order:result.columns.map((_,i)=>i), hidden:new Set(), widths:new Map()};
      states.set(owner,s);
    }
    return s;
  }
  function indices(result, owner = result) {
    const s=state(result,owner); return s.order.filter(i=>!s.hidden.has(i));
  }
  function configure(result, owner, order, hidden) {
    const n=result.columns.length, all=new Set(order), hide=new Set(hidden);
    if(order.length!==n || all.size!==n || order.some(i=>!Number.isInteger(i)||i<0||i>=n)
      || [...hide].some(i=>!all.has(i)) || (n && hide.size===n)) throw Error("Invalid column layout");
    const s = state(result, owner);
    s.order = order.slice();
    s.hidden = hide;
  }
  function move(result, owner, source, target, after) {
    const s = state(result, owner);
    if (source === target || !s.order.includes(source) || !s.order.includes(target) ||
        s.hidden.has(source) || s.hidden.has(target)) return false;
    s.order.splice(s.order.indexOf(source), 1);
    s.order.splice(s.order.indexOf(target) + Number(after), 0, source);
    return true;
  }
  // Pointer events keep reorder separate from the native file-drop handler on Windows.
  function bindReorder(element, findTarget, onDrop, skip) {
    element.classList.add("reorderable");
    element.onpointerdown = (start) => {
      if (start.button !== 0 || !start.isPrimary || skip?.(start.target)) return;
      let dragging = false, target = null, after = false;
      const clear = () => target?.classList.remove("reorder-before", "reorder-after");
      const track = (event) => {
        if (event.pointerId !== start.pointerId || !element.isConnected) return;
        if (!dragging && Math.hypot(event.clientX - start.clientX, event.clientY - start.clientY) < 5) return;
        if (!dragging) { dragging = true; element.setPointerCapture?.(start.pointerId); }
        event.preventDefault();
        clear();
        target = findTarget(document.elementFromPoint(event.clientX, event.clientY));
        if (!target || target === element) { target = null; return; }
        const rect = target.getBoundingClientRect();
        after = event.clientX >= rect.left + rect.width / 2;
        target.classList.add(after ? "reorder-after" : "reorder-before");
      };
      const finish = (event) => {
        if (event.pointerId !== start.pointerId) return;
        window.removeEventListener("pointermove", track);
        window.removeEventListener("pointerup", finish);
        window.removeEventListener("pointercancel", finish);
        clear();
        if (!dragging || event.type !== "pointerup") return;
        const suppressClick = (click) => click.stopImmediatePropagation();
        element.addEventListener("click", suppressClick, {once:true, capture:true});
        setTimeout(() => element.removeEventListener("click", suppressClick, true), 0);
        if (target && element.isConnected) onDrop(target, after);
      };
      window.addEventListener("pointermove", track, {passive:false});
      window.addEventListener("pointerup", finish);
      window.addEventListener("pointercancel", finish);
    };
  }
  function bindHeader(table, result, owner, onChange) {
    const head = table?.tHead, headers = head?.querySelectorAll("th[data-col]");
    if (!headers) return;
    const layout = state(result, owner);
    const columns = Array.from(headers);
    const colgroup = Array.from(table.querySelectorAll?.("col") || []).slice(-columns.length);
    for (const [index, header] of columns.entries()) {
      const col = Number(header.dataset.col);
      bindReorder(header, element => {
        const target = element?.closest("th[data-col]");
        return target && head.contains(target) ? target : null;
      }, (target, after) => {
        if (move(result, owner, Number(header.dataset.col), Number(target.dataset.col), after)) onChange();
      }, target => target?.closest?.(".grid-column-resize"));
      if (!colgroup[index]) continue;
      const handle = document.createElement("span");
      handle.className = "grid-column-resize";
      handle.title = tr("result_column_resize");
      handle.setAttribute("aria-hidden", "true");
      handle.onpointerdown = event => {
        if (event.button !== 0 || !event.isPrimary) return;
        event.preventDefault();
        handle.setPointerCapture(event.pointerId);
        const width = header.getBoundingClientRect().width, total = table.getBoundingClientRect().width;
        handle.onpointermove = moveEvent => {
          if (moveEvent.pointerId !== event.pointerId) return;
          const next = Math.round(Math.min(2000, Math.max(52, width + moveEvent.clientX - event.clientX)));
          layout.widths.set(col, next);
          colgroup[index].style.width = next + "px";
          table.style.width = Math.round(total - width + next) + "px";
        };
        const finish = () => { handle.onpointermove = null; };
        handle.onlostpointercapture = finish;
        handle.onpointerup = finish;
        handle.onpointercancel = finish;
      };
      handle.ondblclick = event => {
        event.stopPropagation();
        layout.widths.delete(col);
        onChange();
      };
      header.appendChild(handle);
    }
  }
  function width(result, owner, column, fallback) {
    return state(result, owner).widths.get(column) ?? fallback;
  }
  function show(options) {
    const {result,owner=result,onChange,onSave,canSave}=options,s=state(result,owner);
    const order=s.order.slice(), hidden=new Set(s.hidden);
    const dlg=document.createElement("dialog");dlg.className="column-settings";
    const heading=document.createElement("h2");heading.dataset.i18n="result_column_visibility";heading.textContent=tr(heading.dataset.i18n);dlg.appendChild(heading);
    const note=document.createElement("p");note.className="hint";
    note.dataset.i18n="result_column_visibility_help";note.textContent=tr(note.dataset.i18n);dlg.appendChild(note);
    const list=document.createElement("div");list.className="column-settings-list";dlg.appendChild(list);
    const actions=document.createElement("div");actions.className="actions";dlg.appendChild(actions);
    const button=(key,fn,primary=false)=>{const b=document.createElement("button");b.type="button";b.className=primary?"primary":"soft";b.dataset.i18n=key;b.textContent=tr(key);b.onclick=fn;actions.appendChild(b);return b;};
    const close=()=>{dlg.close();dlg.remove();};
    const paint=(focusIndex)=>{
      list.replaceChildren();
      order.forEach((col)=>{
        const row=document.createElement("div");row.className="column-settings-row";
        const label=document.createElement("label"),check=document.createElement("input");check.type="checkbox";check.checked=!hidden.has(col);
        check.disabled=!hidden.has(col)&&hidden.size===order.length-1;
        check.onchange=()=>{check.checked?hidden.delete(col):hidden.add(col);paint(col);};
        const name=document.createElement("span");name.textContent=`${col+1}. ${result.columns[col]}`;label.append(check,name);row.appendChild(label);
        list.appendChild(row);if(col===focusIndex)check.focus();
      });
    };
    button("result_column_show_all",()=>{hidden.clear();paint();});
    if (onSave) {
      button("save_result_veqsql", () => { close(); onSave(); }).disabled = canSave ? !canSave() : false;
    }
    button("cancel",close);
    button("result_column_apply",()=>{configure(result,owner,order,[...hidden]);close();onChange();},true);
    dlg.addEventListener("cancel",e=>{e.preventDefault();close();});
    document.body.appendChild(dlg);paint();dlg.showModal();
  }
  function attachMenu(container, tabButton, options) {
    tabButton.classList.add("result-with-menu");
    const button=document.createElement("button");button.type="button";button.className="rtab-menu"+(tabButton.classList.contains("active")?" active":"");
    button.textContent="⋮";button.title=tr("result_column_visibility");
    button.setAttribute("aria-label",`${tabButton.textContent}: ${button.title}`);button.setAttribute("aria-haspopup","dialog");
    button.onclick=()=>{options.onSelect();show(options);};container.appendChild(button);
  }
  globalThis.VeqSqlResultColumns={indices,configure,move,bindReorder,bindHeader,attachMenu,width};
})();
