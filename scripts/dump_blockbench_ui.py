import json
from playwright.sync_api import sync_playwright
JS = r"""
() => {
  function iconName(ic){ if(!ic) return ''; if (typeof ic==='string') return ic; return ''; }
  function walk(list){
    let out=[];
    for (let item of list) {
      if (item === '_' || item === undefined) { out.push('_'); continue; }
      if (typeof item === 'string') {
        if (item.startsWith('#')) { out.push('#'+item.slice(1)); continue;}
        let bi = BarItems[item]; if (!bi) { out.push({id:item, missing:true}); continue; }
        item = bi;
      }
      let o = {id:item.id, name: item.name ? tl(item.name) : '', icon: iconName(item.icon)};
      try { if (item.keybind && item.keybind.key) o.key = item.keybind.getText(); } catch(e){}
      try { if (item.condition !== undefined) o.cond = Condition(item.condition); } catch(e){}
      let ch = item.children;
      if (typeof ch === 'function') { try { ch = ch(); } catch(e){ ch=null; } }
      if (ch instanceof Array) o.children = walk(ch);
      out.push(o);
    }
    return out;
  }
  let menus = {};
  for (let k in MenuBar.menus) {
    let m = MenuBar.menus[k];
    menus[k] = {label: m.label ? m.label.textContent : k, cond: (()=>{try{return Condition(m.condition)}catch(e){return null}})(), items: walk(m.structure)};
  }
  let toolbars = {};
  for (let k in Toolbars) {
    let t = Toolbars[k];
    toolbars[k] = (t.children||[]).map(c => {
      if (c === '_' || typeof c === 'string') return c;
      let vis = true; try { vis = Condition(c.condition); } catch(e){}
      let o = {id:c.id, name:c.name?tl(c.name):'', icon: iconName(c.icon), type: c.type, vis};
      try { if (c.keybind && c.keybind.key) o.key = c.keybind.getText(); } catch(e){}
      if (c.type === 'select' && c.options) { o.options = Object.fromEntries(Object.entries(c.options).map(([k,v]) => [k, typeof v === 'string' ? tl(v) : (v && v.name ? tl(v.name) : k)])); o.value = c.value; }
      return o;
    });
  }
  let panels = {};
  for (let k in Panels) {
    let p = Panels[k];
    let visible = false; try { visible = !!(p.node && p.node.isConnected && p.node.offsetParent !== null); } catch(e){}
    panels[k] = {visible, folded: p.folded, attached: p.attached_to || null, tabs: (p.attached_panels||[]).map(x=>x.id), node_rect: (p.node && p.node.getBoundingClientRect) ? (r=>[Math.round(r.x),Math.round(r.y),Math.round(r.width),Math.round(r.height)])(p.node.getBoundingClientRect()) : null, name: p.name, icon: iconName(p.icon), slot: p.slot, default_position: p.default_position, cond: (()=>{try{return Condition(p.condition)}catch(e){return null}})(), toolbars: Object.keys(p.toolbars||{})};
  }
  let modedata = null; try { modedata = JSON.parse(JSON.stringify(Interface.getModeData())); } catch(e){}
  return {menus, toolbars, panels, mode: Modes.selected && Modes.selected.id, modedata};
}
"""
with sync_playwright() as p:
    b = p.chromium.launch(executable_path="/usr/bin/google-chrome", args=["--use-gl=angle","--use-angle=swiftshader","--enable-unsafe-swiftshader"])
    ctx = b.new_context(viewport={"width":1400,"height":900})
    ctx.add_init_script("""localStorage.setItem('settings', JSON.stringify({language:{value:'pt_br'}, interface_mode:{value:'desktop'}}));""")
    pg = ctx.new_page()
    pg.goto("http://127.0.0.1:8090/index.html"); pg.wait_for_timeout(7000)
    res = {"start": pg.evaluate(JS)}
    for fmt in ["bedrock", "java_block", "free"]:
        pg.evaluate(f"newProject(Formats['{fmt}']); BarItems.add_cube.trigger()"); pg.wait_for_timeout(1200)
        res[fmt] = {}
        modes = ["edit","paint","display","animate"]
        for mode in modes:
            try:
                pg.evaluate(f"Modes.options.{mode}.select()"); pg.wait_for_timeout(800)
                res[fmt][mode] = pg.evaluate(JS)
            except Exception as e:
                res[fmt][mode] = str(e)
    json.dump(res, open("bb_ui.json","w"), ensure_ascii=False, indent=1)
    b.close()
