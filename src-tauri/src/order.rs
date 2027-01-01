//! Load order and the dependency graph between the mods of the runner in use.
//!
//! Dependencies come from each install record's `needs` list (`mod:<id>`): a mod that needs another
//! one has to load after it. The graph is saved as a list of node ids in `Settings.load_order`, and
//! the editor on the "Your mods" page drags it around, sorts it by dependencies and reports cycles.

use std::collections::BTreeSet;

use serde::Serialize;

/// One mod or file on the load order board, as the graph needs it.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub uid: String,
    pub version: Option<String>,
    /// Switched on in the runner right now (its files are where the runner reads them).
    pub enabled: bool,
    /// The mods it says it needs, with the `mod:` prefix already taken off.
    pub needs: Vec<String>,
    /// `mod` for an install record that can be switched, `file` for a mod Palm only sees on disk.
    pub kind: &'static str,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    pub id: String,
    pub name: String,
    pub uid: String,
    pub version: Option<String>,
    pub enabled: bool,
    pub kind: String,
    /// Nodes that must load before this one.
    pub deps: Vec<String>,
    /// Nodes that need this one.
    pub dependents: Vec<String>,
    /// Required mods nobody installed.
    pub missing: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Graph {
    /// In the order they load in: the saved order first, then whatever is new by name.
    pub nodes: Vec<Node>,
    /// Loops of dependencies, each as the names of its members. Empty when the order is sound.
    pub cycles: Vec<Vec<String>>,
    /// [mod name, required name] for requirements that are not installed.
    pub missing: Vec<[String; 2]>,
    /// [mod name, required name] where the required mod is installed but switched off.
    pub disabled_deps: Vec<[String; 2]>,
    /// Record ids of switched-off prerequisites that can be switched on to fix the order.
    pub fixable: Vec<String>,
}

/// Does a mod with this uid and name answer the requirement `req`? Records name a dependency by
/// manifest id or by the id its site gives it, and people sometimes write the mod's name; all count.
fn matches(uid: &str, name: &str, req: &str) -> bool {
    let req = req.trim().to_ascii_lowercase();
    !req.is_empty()
        && (uid.to_ascii_lowercase() == req || uid.to_ascii_lowercase().ends_with(&format!(":{req}")) || name.to_ascii_lowercase() == req)
}

/// Build the graph for these items and the saved order, without touching the disk.
pub fn build(items: &[Item], saved: &[String]) -> Graph {
    let mut nodes: Vec<Node> = items
        .iter()
        .map(|i| Node {
            id: i.id.clone(),
            name: i.name.clone(),
            uid: i.uid.clone(),
            version: i.version.clone(),
            enabled: i.enabled,
            kind: i.kind.to_string(),
            deps: vec![],
            dependents: vec![],
            missing: vec![],
        })
        .collect();
    // Reorder: ids in `saved` come first in that order, everything else follows by name.
    let pos = |n: &Node| saved.iter().position(|s| s == &n.id).unwrap_or(usize::MAX);
    nodes.sort_by(|a, b| pos(a).cmp(&pos(b)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    let at: std::collections::BTreeMap<String, usize> = nodes.iter().enumerate().map(|(i, n)| (n.id.clone(), i)).collect();

    let mut graph = Graph { nodes, ..Default::default() };
    for item in items {
        let Some(&me) = at.get(&item.id) else { continue };
        for req in &item.needs {
            let target = graph.nodes.iter().find(|n| n.id != item.id && (n.id.eq_ignore_ascii_case(req.trim()) || matches(&n.uid, &n.name, req)));
            match target {
                Some(t) => {
                    let tid = t.id.clone();
                    if !graph.nodes[me].deps.contains(&tid) {
                        graph.nodes[me].deps.push(tid.clone());
                    }
                    if let Some(&ti) = at.get(&tid)
                        && !graph.nodes[ti].dependents.contains(&item.id)
                    {
                        graph.nodes[ti].dependents.push(item.id.clone());
                    }
                }
                None => {
                    if !graph.nodes[me].missing.iter().any(|m| m.eq_ignore_ascii_case(req.trim())) {
                        graph.nodes[me].missing.push(req.trim().to_string());
                    }
                    graph.missing.push([item.name.clone(), req.trim().to_string()]);
                }
            }
        }
    }

    graph.cycles = cycles(&graph.nodes);
    // Switched-off prerequisites of switched-on mods, directly or further down the chain.
    let by_id: std::collections::BTreeMap<&str, &Node> = graph.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut fixable: BTreeSet<String> = BTreeSet::new();
    for node in &graph.nodes {
        if !node.enabled {
            continue;
        }
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut queue: Vec<String> = node.deps.clone();
        while let Some(id) = queue.pop() {
            if !seen.insert(id.clone()) {
                continue;
            }
            let Some(dep) = by_id.get(id.as_str()) else { continue };
            if !dep.enabled {
                let pair = [node.name.clone(), dep.name.clone()];
                if !graph.disabled_deps.contains(&pair) {
                    graph.disabled_deps.push(pair);
                }
                if dep.kind == "mod" {
                    fixable.insert(dep.id.clone());
                }
            }
            queue.extend(dep.deps.iter().cloned());
        }
    }
    graph.fixable = fixable.into_iter().collect();
    graph
}

/// Every loop of dependencies, each listed once with the alphabetically first member at the front.
fn cycles(nodes: &[Node]) -> Vec<Vec<String>> {
    let at: std::collections::BTreeMap<&str, usize> = nodes.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
    let mut color = vec![0u8; nodes.len()]; // 0 new, 1 on the stack, 2 done
    let mut stack: Vec<usize> = vec![];
    let mut found: Vec<Vec<String>> = vec![];
    // Iterative DFS so a long chain cannot overflow the stack.
    fn walk(start: usize, nodes: &[Node], at: &std::collections::BTreeMap<&str, usize>, color: &mut [u8], stack: &mut Vec<usize>, found: &mut Vec<Vec<String>>) {
        let mut work: Vec<(usize, usize)> = vec![(start, 0)];
        color[start] = 1;
        stack.push(start);
        while let Some((u, next)) = work.last_mut() {
            let u = *u;
            if *next < nodes[u].deps.len() {
                let dep = &nodes[u].deps[*next];
                *next += 1;
                if let Some(&v) = at.get(dep.as_str()) {
                    if color[v] == 1 {
                        // Back edge: the loop is the stack from v to u.
                        if let Some(pos) = stack.iter().position(|&x| x == v) {
                            let mut loop_nodes: Vec<usize> = stack[pos..].to_vec();
                            loop_nodes.sort_by_key(|&i| nodes[i].name.to_lowercase());
                            let names: Vec<String> = loop_nodes.iter().map(|&i| nodes[i].name.clone()).collect();
                            if !found.contains(&names) {
                                found.push(names);
                            }
                        }
                    } else if color[v] == 0 {
                        color[v] = 1;
                        stack.push(v);
                        work.push((v, 0));
                    }
                }
            } else {
                color[u] = 2;
                stack.pop();
                work.pop();
            }
        }
    }
    for i in 0..nodes.len() {
        if color[i] == 0 {
            walk(i, nodes, &at, &mut color, &mut stack, &mut found);
        }
    }
    found.sort();
    found
}

/// The ids in an order where every requirement comes before the mods that need it. Members of a
/// loop stay together at the end, in their present order. Requirements not on the board are ignored.
pub fn sorted(graph: &Graph) -> Vec<String> {
    let idx: std::collections::BTreeMap<&str, usize> = graph.nodes.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
    let n = graph.nodes.len();
    let mut indeg = vec![0usize; n];
    let mut after: Vec<Vec<usize>> = vec![vec![]; n];
    for (i, node) in graph.nodes.iter().enumerate() {
        for dep in &node.deps {
            if let Some(&j) = idx.get(dep.as_str()) {
                indeg[i] += 1;
                after[j].push(i);
            }
        }
    }
    let mut ready: BTreeSet<(usize, usize)> = (0..n).filter(|&i| indeg[i] == 0).map(|i| (i, i)).collect();
    let mut out: Vec<usize> = vec![];
    let mut done = vec![false; n];
    while let Some(&(_, i)) = ready.iter().next() {
        ready.remove(&(i, i));
        out.push(i);
        done[i] = true;
        for &j in &after[i] {
            indeg[j] -= 1;
            if indeg[j] == 0 {
                ready.insert((j, j));
            }
        }
    }
    // What is left sits in a loop: keep it in the order it is shown in.
    for (i, _) in graph.nodes.iter().enumerate() {
        if !done[i] {
            out.push(i);
        }
    }
    out.into_iter().map(|i| graph.nodes[i].id.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, name: &str, enabled: bool, needs: &[&str]) -> Item {
        Item {
            id: id.into(),
            name: name.into(),
            uid: format!("github:me/{id}"),
            version: Some("1.0".into()),
            enabled,
            needs: needs.iter().map(|s| s.to_string()).collect(),
            kind: "mod",
        }
    }

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn requirements_come_before_the_mods_that_need_them() {
        let items = [item("a", "Alpha", true, &["b"]), item("b", "Beta", true, &[]), item("c", "Gamma", true, &[])];
        let g = build(&items, &ids(&["a", "b", "c"]));
        assert!(g.cycles.is_empty() && g.missing.is_empty() && g.disabled_deps.is_empty());
        assert_eq!(g.nodes[0].id, "a");
        assert_eq!(g.nodes[0].deps, ids(&["b"]));
        assert_eq!(g.nodes[1].dependents, ids(&["a"]));
        assert_eq!(sorted(&g), ids(&["b", "a", "c"]));
    }

    #[test]
    fn loops_are_reported_and_still_listed() {
        let items = [item("x", "Xray", true, &["y"]), item("y", "Yankee", true, &["x"]), item("z", "Zulu", true, &[])];
        let g = build(&items, &[]);
        assert_eq!(g.cycles, vec![vec!["Xray".to_string(), "Yankee".to_string()]]);
        let order = sorted(&g);
        assert_eq!(order, ids(&["z", "x", "y"]), "free mods load first, the loop keeps its order at the end");
    }

    #[test]
    fn missing_requirements_are_listed_by_name() {
        let g = build(&[item("a", "Alpha", true, &["ghost"])], &[]);
        assert_eq!(g.missing, vec![["Alpha".to_string(), "ghost".to_string()]]);
        assert_eq!(g.nodes[0].missing, ids(&["ghost"]));
    }

    #[test]
    fn disabled_prerequisites_are_fixable() {
        let g = build(&[item("a", "Alpha", true, &["b"]), item("b", "Beta", false, &[])], &[]);
        assert_eq!(g.disabled_deps, vec![["Alpha".to_string(), "Beta".to_string()]]);
        assert_eq!(g.fixable, ids(&["b"]));
        assert_eq!(sorted(&g), ids(&["b", "a"]));
    }

    #[test]
    fn a_requirement_may_name_a_site_id_or_an_installed_name() {
        let mut b = item("b", "Beta", true, &[]);
        b.uid = "gta6mods:beta-mod".into();
        let g = build(&[item("a", "Alpha", true, &["beta-mod"]), b], &[]);
        assert!(g.missing.is_empty());
        assert_eq!(g.nodes.iter().find(|n| n.id == "a").unwrap().deps, ids(&["b"]));
        let items = [item("a", "Alpha", true, &["Beta"]), item("b", "Beta", true, &[])];
        let g = build(&items, &[]);
        assert!(g.missing.is_empty());
    }

    #[test]
    fn the_saved_order_leads_and_new_mods_follow_by_name() {
        let items = [item("a", "Alpha", true, &[]), item("b", "Beta", true, &[]), item("c", "Gamma", true, &[])];
        let g = build(&items, &ids(&["c", "a"]));
        assert_eq!(g.nodes.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), ["c", "a", "b"]);
        assert_eq!(sorted(&g), ids(&["c", "a", "b"]));
    }

    #[test]
    fn a_chain_of_three_keeps_every_requirement_earlier() {
        let items = [item("a", "A", true, &["b"]), item("b", "B", true, &["c"]), item("c", "C", true, &[])];
        assert_eq!(sorted(&build(&items, &ids(&["a", "b", "c"]))), ids(&["c", "b", "a"]));
    }
}
