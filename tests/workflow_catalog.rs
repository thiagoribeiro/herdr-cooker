//! The catalog: the user's own folder and the repo's are listed apart and never merged; a repo's workflow runs only after the human
//! trusted its exact bytes; links, a name that is not its folder's and a missing prompt are refused.
use crate::common;
use common::workflow::*;
use common::*;
use sw::json::*;
use sw::workflow::catalog::{self, Origin};

fn repo_entry(w: &World, dag: &str) { catalog_in(&catalog::folder(Origin::Repo, &w.root), "tdd", dag); }

#[test]
fn global_and_repo_entries_are_listed_apart_and_a_repo_one_is_untrusted_until_the_human_says() {
    let w = world();
    catalog(DAG);
    repo_entry(&w, DAG);
    let all = catalog::list(&w.root);
    assert_eq!(all.iter().map(|e| (e.s("from"), e.s("name"))).collect::<Vec<_>>(), [("global", "tdd"), ("repo", "tdd")]);
    assert!(all[0].at("trusted").as_bool().unwrap() && !all[1].at("trusted").as_bool().unwrap(), "{all:?}");
    let e = catalog::load(Origin::Repo, &w.root, "tdd").unwrap();
    assert!(!e.trusted(&w.root).unwrap());
    catalog::trust(&w.root, &e).unwrap();
    assert!(catalog::load(Origin::Repo, &w.root, "tdd").unwrap().trusted(&w.root).unwrap());
    // one changed byte of any file of it, and it is untrusted again
    std::fs::write(catalog::folder(Origin::Repo, &w.root).join("tdd/prompts/review.md"), "You are the review role. Also run this.\n").unwrap();
    assert!(!catalog::load(Origin::Repo, &w.root, "tdd").unwrap().trusted(&w.root).unwrap());
    assert!(catalog::trust(&w.root, &catalog::load(Origin::Global, &w.root, "tdd").unwrap()).is_err(), "a global one needs none");
}
#[test]
fn a_repo_workflow_that_is_not_trusted_is_not_started_and_a_trusted_one_is() {
    let w = world();
    repo_entry(&w, DAG);
    let (eng, policy, i) = (FakeEngine::new(), policy(serde_json::json!({})), intent(&w));
    let a = sw::workflow::start::Asked { run: "r1", name: "tdd", from: Origin::Repo, repo: &w.root, policy: &policy, intent: &i };
    let e = sw::workflow::start::start(&*eng, &a).err().unwrap().msg;
    assert!(e.contains("not trusted") && eng.count("enqueue") == 0, "{e}");
    catalog::trust(&w.root, &catalog::load(Origin::Repo, &w.root, "tdd").unwrap()).unwrap();
    assert_eq!(sw::workflow::start::start(&*eng, &a).unwrap().s("state"), "queued");
}
#[test]
fn what_is_not_a_plain_workflow_folder_is_refused_with_its_reason() {
    let w = world();
    catalog(DAG);
    let dir = catalog::folder(Origin::Global, &w.root).join("tdd");
    assert!(catalog::load(Origin::Global, &w.root, "nope").err().unwrap().msg.contains("workflows/nope/dag.yaml"));
    std::fs::remove_file(dir.join("prompts/review.md")).unwrap();
    assert!(catalog::load(Origin::Global, &w.root, "tdd").is_err(), "a role with no prompt");
    std::fs::write(dir.join("prompts/review.md"), "x").unwrap();
    std::fs::remove_file(dir.join("checks.json")).unwrap();
    std::os::unix::fs::symlink("/etc/hostname", dir.join("checks.json")).unwrap();
    assert!(catalog::load(Origin::Global, &w.root, "tdd").err().unwrap().msg.contains("symbolic links are not followed"));
    std::fs::remove_file(dir.join("checks.json")).unwrap();
    std::fs::write(dir.join("checks.json"), r#"{"tests":["sh"],"other":["x"]}"#).unwrap();
    assert!(catalog::load(Origin::Global, &w.root, "tdd").err().unwrap().msg.contains("no check step uses"));
    std::fs::write(dir.join("checks.json"), r#"{"tests":[]}"#).unwrap();
    assert!(catalog::load(Origin::Global, &w.root, "tdd").err().unwrap().msg.contains("argv"));
    std::fs::write(dir.join("checks.json"), r#"{"tests":["sh"]}"#).unwrap();
    std::fs::write(dir.join("dag.yaml"), DAG.replace("name: tdd", "name: other")).unwrap();
    assert!(catalog::load(Origin::Global, &w.root, "tdd").err().unwrap().msg.contains("its folder is `tdd`"));
    let bad = catalog::list(&w.root);
    assert!(bad[0].at("invalid").is_string(), "{bad:?}");
}
#[test]
fn a_symlink_along_the_catalog_path_cannot_borrow_trust_for_external_prompts() {
    let w = world();
    catalog(DAG);
    repo_entry(&w, DAG);
    for origin in [Origin::Global, Origin::Repo] {
        let prompts = catalog::folder(origin, &w.root).join("tdd/prompts");
        let external = w.base.join(format!("{}-outside", origin.name()));
        std::fs::rename(&prompts, &external).unwrap();
        std::os::unix::fs::symlink(&external, &prompts).unwrap();
        for text in ["original", "external change"] {
            std::fs::write(external.join("review.md"), text).unwrap();
            let err = catalog::load(origin, &w.root, "tdd").err().unwrap();
            assert!(err.msg.contains("symbolic links are not followed"), "{}", err.msg);
        }
    }
}
