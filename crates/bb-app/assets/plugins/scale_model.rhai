// name: Redimensionar modelo
// description: Dobra ou reduz pela metade o modelo inteiro (cubos, pivôs e ossos) a partir da origem.
// author: Blockrust
// action: double | Dobrar o tamanho (×2)
// action: half | Metade do tamanho (×0,5)

fn scale_all(project, k) {
    for i in 0..project.elements.len() {
        let e = project.elements[i];
        for key in ["from", "to", "origin"] {
            if key in e {
                for a in 0..3 { e[key][a] *= k; }
            }
        }
        project.elements[i] = e;
    }
    if "groups" in project {
        for i in 0..project.groups.len() {
            let g = project.groups[i];
            if "origin" in g {
                for a in 0..3 { g.origin[a] *= k; }
            }
            project.groups[i] = g;
        }
    }
    log(`escala ×${k}; a textura não muda (repinte ou ajuste a UV se precisar)`);
    project
}

fn double(project, selected) { scale_all(project, 2.0) }
fn half(project, selected) { scale_all(project, 0.5) }
