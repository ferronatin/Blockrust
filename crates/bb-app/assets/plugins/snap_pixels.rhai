// name: Arredondar para pixels
// description: Arredonda cubos, pivôs e ossos para pixels inteiros (ou meios pixels), como nos modelos do Minecraft.
// author: Blockrust
// action: snap | Arredondar para pixels inteiros
// action: snap_half | Arredondar para meio pixel

fn snap_all(project, step) {
    let n = 0;
    for i in 0..project.elements.len() {
        let e = project.elements[i];
        for key in ["from", "to", "origin"] {
            if key in e {
                for a in 0..3 {
                    e[key][a] = round_to(e[key][a], step);
                }
            }
        }
        project.elements[i] = e;
        n += 1;
    }
    if "groups" in project {
        for i in 0..project.groups.len() {
            let g = project.groups[i];
            if "origin" in g {
                for a in 0..3 {
                    g.origin[a] = round_to(g.origin[a], step);
                }
            }
            project.groups[i] = g;
        }
    }
    log(`${n} elementos arredondados`);
    project
}

fn snap(project, selected) {
    snap_all(project, 1.0)
}

fn snap_half(project, selected) {
    snap_all(project, 0.5)
}
