// name: Renomear em sequência
// description: Dá nomes limpos aos cubos: o nome do primeiro selecionado (ou "cube") seguido de _1, _2, _3...
// author: Blockrust
// action: rename | Renomear selecionados em sequência

fn rename(project, selected) {
    let base = "";
    let n = 0;
    for i in 0..project.elements.len() {
        let e = project.elements[i];
        if selected.len() == 0 || selected.contains(e.uuid) {
            if base == "" {
                base = e.name;
                // Strip a trailing _N so renaming twice stays clean.
                let parts = base.split("_");
                if parts.len() > 1 {
                    let last = parts[parts.len() - 1];
                    let digits = last.len() > 0;
                    for c in last.to_chars() {
                        if c < '0' || c > '9' { digits = false; }
                    }
                    if digits {
                        parts.pop();
                        base = parts.reduce(|a, b| a + "_" + b);
                    }
                }
                if base == "" { base = "cube"; }
            }
            n += 1;
            e.name = `${base}_${n}`;
            project.elements[i] = e;
        }
    }
    log(`${n} cubos renomeados`);
    project
}
