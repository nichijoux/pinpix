use super::*;
use crate::settings::Profile;
use std::{collections::HashMap, sync::Arc};

/// Display state deliberately excludes the URL and credential.
#[derive(Default, Clone)]
pub struct List {
    pub loading: bool,
    pub fetched: bool,
    pub models: Vec<String>,
    pub error: String,
}
struct Fetch {
    cfg: Provider,
    token: Cancel,
}
struct Entry {
    fetch: Arc<Fetch>,
    state: List,
}
impl Entry {
    fn matches(&self, p: &Profile) -> bool {
        let cfg = &self.fetch.cfg;
        p.config.base_url == cfg.base_url && p.config.api_key == cfg.api_key
    }
}
impl Drop for Entry {
    fn drop(&mut self) {
        self.fetch.token.cancel()
    }
}
pub struct Request {
    id: String,
    fetch: Arc<Fetch>,
}
impl Request {
    pub fn execute(&self) -> Result<Vec<String>> {
        list(&self.fetch.cfg, &self.fetch.token)
    }
}

#[derive(Default)]
pub struct Catalog {
    entries: HashMap<String, Entry>,
}
impl Catalog {
    pub fn get(&self, p: &Profile) -> Option<&List> {
        self.entries
            .get(&p.id)
            .filter(|e| e.matches(p))
            .map(|e| &e.state)
    }
    pub fn forget(&mut self, id: &str) {
        self.entries.remove(id);
    }
    pub fn begin(&mut self, p: &Profile) -> Option<Request> {
        let mut state = match self.entries.get_mut(&p.id).filter(|e| e.matches(p)) {
            Some(e) if e.state.loading => return None,
            Some(e) => std::mem::take(&mut e.state),
            None => List::default(),
        };
        state.loading = true;
        state.error.clear();
        // Each fetch has a distinct identity even after deleting and re-adding a profile.
        let fetch = Arc::new(Fetch {
            cfg: p.config.clone(),
            token: Cancel::default(),
        });
        let id = p.id.clone();
        self.entries.insert(
            id.clone(),
            Entry {
                fetch: fetch.clone(),
                state,
            },
        );
        Some(Request { id, fetch })
    }
    pub fn finish(&mut self, req: Request, result: Result<Vec<String>>) {
        let Some(slot) = self
            .entries
            .get_mut(&req.id)
            .filter(|e| Arc::ptr_eq(&e.fetch, &req.fetch))
        else {
            return;
        };
        slot.state.loading = false;
        match result {
            Ok(models) => {
                slot.state.fetched = true;
                slot.state.models = models
            }
            Err(e) => slot.state.error = format!("{e:#}"),
        }
    }
}
