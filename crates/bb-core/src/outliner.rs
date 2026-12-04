use crate::Uuid;

/// A node of the outliner tree. Elements and groups are stored flat in the
/// [`crate::Project`]; the tree only holds their UUIDs.
#[derive(Clone, Debug, PartialEq)]
pub enum OutlinerNode {
    Element(Uuid),
    Group {
        uuid: Uuid,
        is_open: bool,
        children: Vec<OutlinerNode>,
    },
}

impl OutlinerNode {
    pub fn uuid(&self) -> Uuid {
        match self {
            OutlinerNode::Element(u) => *u,
            OutlinerNode::Group { uuid, .. } => *uuid,
        }
    }

    pub fn children(&self) -> &[OutlinerNode] {
        match self {
            OutlinerNode::Group { children, .. } => children,
            OutlinerNode::Element(_) => &[],
        }
    }
}

/// Finds the node with `uuid` and returns it.
pub fn find(nodes: &[OutlinerNode], uuid: Uuid) -> Option<&OutlinerNode> {
    for node in nodes {
        if node.uuid() == uuid {
            return Some(node);
        }
        if let Some(found) = find(node.children(), uuid) {
            return Some(found);
        }
    }
    None
}

/// Finds the node with `uuid` and returns a mutable reference.
pub fn find_mut(nodes: &mut [OutlinerNode], uuid: Uuid) -> Option<&mut OutlinerNode> {
    for node in nodes.iter_mut() {
        if node.uuid() == uuid {
            return Some(node);
        }
        if let OutlinerNode::Group { children, .. } = node
            && let Some(found) = find_mut(children, uuid)
        {
            return Some(found);
        }
    }
    None
}

/// Removes the node with `uuid` (and its subtree) and returns it.
pub fn remove(nodes: &mut Vec<OutlinerNode>, uuid: Uuid) -> Option<OutlinerNode> {
    if let Some(pos) = nodes.iter().position(|n| n.uuid() == uuid) {
        return Some(nodes.remove(pos));
    }
    for node in nodes.iter_mut() {
        if let OutlinerNode::Group { children, .. } = node
            && let Some(found) = remove(children, uuid)
        {
            return Some(found);
        }
    }
    None
}

/// Returns the chain of group UUIDs from the root down to the parent of `uuid`.
pub fn ancestors(nodes: &[OutlinerNode], uuid: Uuid) -> Option<Vec<Uuid>> {
    fn walk(nodes: &[OutlinerNode], uuid: Uuid, path: &mut Vec<Uuid>) -> bool {
        for node in nodes {
            if node.uuid() == uuid {
                return true;
            }
            if let OutlinerNode::Group {
                uuid: g, children, ..
            } = node
            {
                path.push(*g);
                if walk(children, uuid, path) {
                    return true;
                }
                path.pop();
            }
        }
        false
    }
    let mut path = Vec::new();
    walk(nodes, uuid, &mut path).then_some(path)
}

/// Calls `f` for every node in depth-first order with its depth.
pub fn visit(nodes: &[OutlinerNode], f: &mut impl FnMut(&OutlinerNode, usize)) {
    fn inner(nodes: &[OutlinerNode], depth: usize, f: &mut impl FnMut(&OutlinerNode, usize)) {
        for node in nodes {
            f(node, depth);
            inner(node.children(), depth + 1, f);
        }
    }
    inner(nodes, 0, f);
}

/// Every UUID in the subtree rooted at `node`, including `node` itself.
pub fn subtree_uuids(node: &OutlinerNode) -> Vec<Uuid> {
    let mut out = vec![node.uuid()];
    visit(node.children(), &mut |n, _| out.push(n.uuid()));
    out
}
