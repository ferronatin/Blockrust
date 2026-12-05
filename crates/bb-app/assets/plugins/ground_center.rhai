// name: Pôr no chão e centralizar
// description: Move o modelo inteiro para ficar em pé no chão (y = 0) e centralizado no meio do bloco.
// author: Blockrust
// action: ground | Pôr no chão
// action: center | Centralizar em X e Z
// action: both | Pôr no chão e centralizar

fn bounds(project) {
    let lo = [1e9, 1e9, 1e9];
    let hi = [-1e9, -1e9, -1e9];
    for e in project.elements {
        if "from" in e {
            for a in 0..3 {
                let f = e.from[a];
                let t = e.to[a];
                if f < lo[a] { lo[a] = f; }
                if t < lo[a] { lo[a] = t; }
                if f > hi[a] { hi[a] = f; }
                if t > hi[a] { hi[a] = t; }
            }
        }
    }
    [lo, hi]
}

fn shift(project, d) {
    for i in 0..project.elements.len() {
        let e = project.elements[i];
        for key in ["from", "to", "origin"] {
            if key in e {
                for a in 0..3 { e[key][a] += d[a]; }
            }
        }
        project.elements[i] = e;
    }
    if "groups" in project {
        for i in 0..project.groups.len() {
            let g = project.groups[i];
            if "origin" in g {
                for a in 0..3 { g.origin[a] += d[a]; }
            }
            project.groups[i] = g;
        }
    }
    project
}

fn target_center(project) {
    // Java blocks/items live in 0..16; other formats are centred on 0.
    if project.meta.model_format == "java_block" { 8.0 } else { 0.0 }
}

fn ground(project, selected) {
    let b = bounds(project);
    log(`subiu ${-b[0][1]} px`);
    shift(project, [0.0, -b[0][1], 0.0])
}

fn center(project, selected) {
    let b = bounds(project);
    let c = target_center(project);
    shift(project, [c - (b[0][0] + b[1][0]) / 2.0, 0.0, c - (b[0][2] + b[1][2]) / 2.0])
}

fn both(project, selected) {
    let p = ground(project, selected);
    center(p, selected)
}
