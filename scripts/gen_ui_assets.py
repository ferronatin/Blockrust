#!/usr/bin/env python3
"""Generates crates/bb-app/assets/ui/ui.json and the subset icon fonts from a
dump of a running Blockbench (see scripts/dump_blockbench_ui.py).

    python3 scripts/gen_ui_assets.py bb_ui.json FONT_DIR path/to/blockbench/lang/pt_br.json

FONT_DIR holds material-icons.ttf, fa-solid-900.ttf, fa-regular-400.ttf,
icomoon.ttf, Assistant-*.ttf, Montserrat-VariableFont_wght.ttf and the maps
material.json, fa.json, icomoon.json (made from Blockbench's fonts and CSS).
"""
import json, sys, os, shutil
from fontTools import subset
from fontTools.ttLib import TTFont

dump = json.load(open(sys.argv[1]))
fonts = sys.argv[2]
LANG = json.load(open(sys.argv[3])) if len(sys.argv) > 3 else {}  # Blockbench lang/pt_br.json
out_dir = os.path.join(os.path.dirname(__file__), '..', 'crates', 'bb-app', 'assets')
material = json.load(open(os.path.join(fonts, 'material.json')))
fa = json.load(open(os.path.join(fonts, 'fa.json')))
icomoon = json.load(open(os.path.join(fonts, 'icomoon.json')))

used = {}
EXTRA_ICONS = [
    'home', 'clear', 'add', 'more_vert', 'expand_more', 'chevron_right', 'chevron_left', 'arrow_forward',
    'visibility', 'visibility_off', 'lock', 'lock_open', 'search', 'folder', 'folder_open', 'check_box',
    'check_box_outline_blank', 'radio_button_checked', 'radio_button_unchecked', 'view_module', 'list',
    'help', 'menu_book', 'open_in_new', 'fiber_manual_record', 'play_arrow', 'pause', 'skip_previous',
    'skip_next', 'image', 'tune', 'menu', 'videocam', 'photo_camera', 'arrow_drop_down', 'expand_less',
    'fa-cube', 'fa-paint-brush', 'fa-film', 'fa-star', 'far.fa-star', 'fas.fa-star', 'icon-format_free',
    'icon-format_block', 'icon-format_bedrock', 'icon-format_bedrock_block', 'icon-format_java',
    'icon-format_optifine', 'icon-player', 'icon-gizmo', 'fa-edit', 'monitor', 'fa-cubes', 'fa-gem',
    'crop_square', 'circle', 'swap_vert', 'colorize', 'settings', 'filter_list', 'timeline', 'flag',
    'keyboard_arrow_down', 'keyboard_arrow_right', 'drag_handle', 'link', 'flip', 'zoom_out_map',
    'fullscreen', 'texture', 'layers', 'animation', 'pets', 'movie', 'local_movies', 'grid_on',
    'person', 'icon-objects', 'icon-bone', 'icon-group', 'stop', 'replay', 'all_inclusive', 'trending_flat',
    'fa-cube', 'brush', 'theaters', 'icon-blockbench_file', 'mode_edit', 'check', 'close',
    'radio_button_checked', 'functions', 'auto_awesome', 'smart_toy', 'library_add', 'add_photo_alternate',
    'deployed_code', 'tune', 'movie', 'fa-angle-right', 'fa-caret-down', 'fa-sort-down', 'minimize',
    'crop_square', 'filter_none', 'close', 'fa-cube', 'web_asset', 'error', 'warning', 'info', 'edit',
    'arrow_drop_up', 'unfold_more', 'fiber_manual_record', 'undo', 'redo', 'delete', 'content_copy',
    'drive_file_rename_outline', 'zoom_in', 'zoom_out', 'save', 'file_open', 'insert_drive_file',
    'fas.fa-cube', 'icon-mirror_x', 'icon-mirror_y', 'shuffle', 'center_focus_strong', 'aspect_ratio',
    'fas.fa-images', 'list_alt', 'arrows_output', 'photo_size_select_large', 'texture', 'brush',
    'fa-arrows-alt', 'height', 'swap_horiz', 'open_in_full', 'speed', 'music_note', 'auto_fix_high',
    'notes', 'fas.fa-gem', 'fa-circle', 'fa-square', 'lens', 'fa-anchor', 'sort', 'loop', 'arrow_right_alt',
    'accessibility', 'filter_frames', 'change_history', 'fa-database', 'border_all', 'shelves', 'view_in_ar', 'threed_rotation', 'videocam',
]

def resolve(name):
    if not name or not isinstance(name, str) or name.startswith('data:') or '/' in name:
        return None
    n = name.strip()
    if n.startswith('icon-'):
        k = n[5:]
        return ('icomoon', icomoon[k]) if k in icomoon else None
    if n.startswith('fa') and ('fa-' in n):
        style = 'fa_regular' if n.startswith('far.') else ('fa_brands' if n.startswith('fab.') else 'fa')
        k = n.split('fa-', 1)[1]
        if k in fa:
            return (style, fa[k])
        return None
    if n in material:
        return ('material', material[n])
    return None

def note(name):
    r = resolve(name)
    if r:
        used[name] = r

def clean(items):
    """Keeps entries visible in Blockbench (cond != False), drops ids-only groups."""
    out = []
    for it in items:
        if isinstance(it, str):
            if it == '_' or it.startswith('#'):
                if out and out[-1] != '_':
                    out.append('_')
            continue
        if it.get('missing'):
            continue
        if it.get('cond') is False:
            continue
        children = it.get('children')
        if not it.get('name') and children is None:
            # Group markers (file_options, project, ...) act as separators.
            if out and out[-1] != '_':
                out.append('_')
            continue
        if not it.get('name'):
            continue
        e = {'id': it['id'], 'name': it['name']}
        if it.get('icon'):
            e['icon'] = it['icon']; note(it['icon'])
        if it.get('key'):
            e['key'] = it['key']
        if children is not None:
            e['children'] = clean(children)
        out.append(e)
    while out and out[0] == '_':
        out.pop(0)
    while out and out[-1] == '_':
        out.pop()
    return out

def menus(state):
    res = []
    for mid, m in state['menus'].items():
        if m.get('cond') is False or mid == 'filter':
            # 'filter' only appears when plugins add filters.
            continue
        res.append({'id': mid, 'label': m['label'].strip(), 'items': clean(m['items'])})
    return res

def toolbars(state):
    res = {}
    for tid, items in state['toolbars'].items():
        lst = []
        for c in items:
            if isinstance(c, str):
                if c == '_' or c.startswith('_'):
                    lst.append('_')
                elif c.startswith('+'):
                    lst.append('+')
                continue
            if c.get('vis') is False:
                continue
            e = {k: c[k] for k in ('id', 'name', 'icon', 'type', 'key', 'options', 'value') if c.get(k) not in (None, '')}
            if 'options' in e:
                e['options'] = {k: LANG.get(f"action.{c['id']}.{k}", v if isinstance(v, str) else k)
                                for k, v in e['options'].items()}
            note(c.get('icon'))
            lst.append(e)
        res[tid] = lst
    return res

ui = {'menus': {'start': menus(dump['start'])}, 'toolbars': {}, 'panels': {}}
for fmt in ('bedrock', 'java_block', 'free'):
    for mode, state in dump[fmt].items():
        if isinstance(state, str):
            continue
        key = f'{fmt}/{mode}'
        ui['menus'][key] = menus(state)
        ui['toolbars'][key] = toolbars(state)
        ui['panels'][key] = {k: {'name': v['name'], 'icon': v['icon'], 'rect': v['node_rect']}
                             for k, v in state['panels'].items() if v['visible']}
        for v in state['panels'].values():
            note(v.get('icon'))
for n in EXTRA_ICONS:
    note(n)
ui['icons'] = used
os.makedirs(os.path.join(out_dir, 'ui'), exist_ok=True)
json.dump(ui, open(os.path.join(out_dir, 'ui', 'ui.json'), 'w'), ensure_ascii=False, separators=(',', ':'))

# Subset icon fonts to the glyphs in use.
by_font = {}
for name, (font, cp) in used.items():
    by_font.setdefault(font, set()).add(cp)
files = {'material': 'material-icons.ttf', 'fa': 'fa-solid-900.ttf', 'fa_regular': 'fa-regular-400.ttf', 'fa_brands': 'fa-brands-400.ttf', 'icomoon': 'icomoon.ttf'}
os.makedirs(os.path.join(out_dir, 'fonts'), exist_ok=True)
for font, file in files.items():
    cps = by_font.get(font, set())
    opts = subset.Options(); opts.layout_features = []; opts.notdef_outline = True; opts.name_IDs = ['*']
    f = TTFont(os.path.join(fonts, file))
    s = subset.Subsetter(opts); s.populate(unicodes=sorted(cps) or [0x20]); s.subset(f)
    f.save(os.path.join(out_dir, 'fonts', file))
for file in ('Assistant-Regular.ttf', 'Assistant-SemiBold.ttf'):
    shutil.copy(os.path.join(fonts, file), os.path.join(out_dir, 'fonts', file))
print(f"{len(ui['menus'])} menu sets, {len(used)} icons:", {k: len(v) for k, v in by_font.items()})
from fontTools.varLib import instancer
instancer.instantiateVariableFont(TTFont(os.path.join(fonts, 'Montserrat-VariableFont_wght.ttf')), {'wght': 200}).save(
    os.path.join(out_dir, 'fonts', 'Montserrat-ExtraLight.ttf'))
instancer.instantiateVariableFont(TTFont(os.path.join(fonts, 'Montserrat-VariableFont_wght.ttf')), {'wght': 600}).save(
    os.path.join(out_dir, 'fonts', 'Montserrat-SemiBold.ttf'))
instancer.instantiateVariableFont(TTFont(os.path.join(fonts, 'Montserrat-VariableFont_wght.ttf')), {'wght': 400}).save(
    os.path.join(out_dir, 'fonts', 'Montserrat-Regular.ttf'))
