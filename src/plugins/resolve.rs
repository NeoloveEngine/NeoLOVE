//! Installs a plugin or package together with what it needs. Everything is
//! downloaded and checked first, so that a project is changed only when all of
//! it can be.
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use super::{
    Family, Manifest, Plugin, Record, clashes, find_all, library,
    packages::{
        at, changed, fetch_release, fingerprint, newest_release, peek, release, sha256, unpack,
        write_records,
    },
    records,
    requirement::Requirement,
};

/// One that is ready to be installed.
pub(super) struct Fetched {
    pub(super) family: Family,
    pub(super) manifest: Manifest,
    package: Vec<u8>,
    source: String,
    /// Nobody asked for it; another needs it.
    pub(super) automatic: bool,
}

impl Fetched {
    pub(super) fn new(family: Family, package: Vec<u8>, source: String) -> Result<Self, String> {
        Ok(Self {
            family,
            manifest: peek(&package, family)?,
            package,
            source,
            automatic: false,
        })
    }
}

/// Who needs a package, and what they say about it.
pub(super) type Wants = Vec<(String, Requirement)>;

pub(super) fn wants(users: &[Plugin], name: &str) -> Wants {
    let manifests = users.iter().map(|user| &user.manifest);
    wants_of(manifests, name)
}

fn wants_of<'a>(manifests: impl Iterator<Item = &'a Manifest>, name: &str) -> Wants {
    manifests
        .filter_map(|manifest| {
            let text = manifest.dependencies.get(name)?;
            Some((
                manifest.name.clone(),
                Requirement::parse(text).unwrap_or_default(),
            ))
        })
        .collect()
}

/// Such as `kit needs ^1.0.0, and tools needs ^2.0.0`.
fn explain(wants: &Wants) -> String {
    let wants: Vec<_> = wants
        .iter()
        .map(|(who, want)| format!("{who} needs {}", want.versions))
        .collect();
    wants.join(", and ")
}

/// Installs `first` and what it needs. Returns them, `first` first.
pub(super) fn install(root: &Path, first: Fetched, force: bool) -> Result<Vec<Manifest>, String> {
    let mut plan = Plan {
        root,
        force,
        installed: Family::ALL
            .into_iter()
            .flat_map(|family| find_all(root, family).0)
            .collect(),
        new: vec![first],
    };
    plan.check_users()?;
    plan.add_requirements()?;
    plan.install()?;
    Ok(plan.new.into_iter().map(|new| new.manifest).collect())
}

struct Plan<'a> {
    root: &'a Path,
    force: bool,
    installed: Vec<Plugin>,
    new: Vec<Fetched>,
}

impl Plan<'_> {
    fn new_one(&self, family: Family, name: &str) -> Option<usize> {
        self.new
            .iter()
            .position(|new| new.family == family && new.manifest.name == name)
    }
    fn installed_one(&self, family: Family, name: &str) -> Option<&Plugin> {
        self.installed
            .iter()
            .find(|plugin| plugin.family == family && plugin.manifest.name == name)
    }

    /// What everything that will be in the project says about a package.
    fn wants(&self, name: &str) -> Wants {
        let kept = self
            .installed
            .iter()
            .filter(|plugin| self.new_one(plugin.family, &plugin.manifest.name).is_none())
            .map(|plugin| &plugin.manifest);
        wants_of(kept.chain(self.new.iter().map(|new| &new.manifest)), name)
    }

    /// Whether what is installed can work with the version that was asked for.
    fn check_users(&self) -> Result<(), String> {
        let first = &self.new[0];
        if self.force || first.family != Family::Package {
            return Ok(());
        }
        let (name, version) = (&first.manifest.name, &first.manifest.version);
        let mut wants = self.wants(name);
        wants.retain(|(_, want)| !want.versions.allow(version));
        if wants.is_empty() {
            return Ok(());
        }
        Err(format!(
            "{name} {version} does not suit this project: {}; use --force to install it anyway",
            explain(&wants)
        ))
    }

    fn add_requirements(&mut self) -> Result<(), String> {
        let mut next = 0;
        // Two packages that keep changing each other's needs must not go on forever.
        for _ in 0..500 {
            let Some(new) = self.new.get(next) else {
                return Ok(());
            };
            let needing = new.manifest.name.clone();
            let (plugins, packages) = (
                new.manifest.requires.clone(),
                new.manifest.dependencies.clone(),
            );
            let failed = |name: &str, error: String| {
                format!("{needing} needs {name}: {error}; nothing was installed")
            };
            for (name, repository) in plugins {
                let family = Family::Plugin;
                if self.new_one(family, &name).is_some()
                    || self.installed_one(family, &name).is_some()
                {
                    continue;
                }
                let plugin = release(family, &repository, None)
                    .and_then(|release| fetch_release(family, &repository, &release))
                    .map_err(|error| failed(&name, error))?;
                self.add(plugin, &name)
                    .map_err(|error| failed(&name, error))?;
            }
            next += 1;
            for name in packages.keys() {
                let changed = self.satisfy(name).map_err(|error| failed(name, error))?;
                // Another version can need other things.
                next = next.min(changed.unwrap_or(next));
            }
        }
        Err("what these packages need goes in circles; nothing was installed".into())
    }

    fn add(&mut self, mut fetched: Fetched, name: &str) -> Result<usize, String> {
        if fetched.manifest.name != name {
            return Err(format!(
                "{} has {}, not {name}",
                fetched.source, fetched.manifest.name
            ));
        }
        fetched.automatic = self
            .installed_one(fetched.family, name)
            .and_then(|plugin| plugin.record.as_ref())
            .is_none_or(|record| record.automatic);
        Ok(match self.new_one(fetched.family, name) {
            Some(index) => {
                self.new[index] = fetched;
                index
            }
            None => {
                self.new.push(fetched);
                self.new.len() - 1
            }
        })
    }

    /// Makes sure that a version of the package `name` will be there that
    /// suits all. Returns its place in `new` if it changed.
    fn satisfy(&mut self, name: &str) -> Result<Option<usize>, String> {
        let wants = self.wants(name);
        let mut repositories = wants
            .iter()
            .filter_map(|(who, want)| Some((who, want.repository.as_ref()?)));
        let repository = repositories.next();
        if let Some((who, one)) = repository
            && let Some((other, another)) =
                repositories.find(|(_, another)| !another.eq_ignore_ascii_case(one))
        {
            return Err(format!(
                "{who} wants the one from {one}, and {other} the one from {another}"
            ));
        }
        let allow = |version: &str| wants.iter().all(|(_, want)| want.versions.allow(version));
        let index = self.new_one(Family::Package, name);
        let installed = self.installed_one(Family::Package, name);
        let source = match index {
            Some(index) => Some(self.new[index].source.clone()),
            None => installed
                .and_then(|package| package.record.as_ref())
                .map(|record| record.source.clone()),
        };
        // The name alone could be that of something else.
        if let (Some((who, wanted)), Some(source)) = (repository, &source)
            && super::packages::valid_repository(source)
            && !source.eq_ignore_ascii_case(wanted)
        {
            return Err(format!(
                "{who} wants the one from {wanted}, and this project has the one from {source}"
            ));
        }
        let version = match index {
            Some(index) => Some(&self.new[index].manifest.version),
            None => installed.map(|package| &package.manifest.version),
        };
        if let Some(version) = version {
            if allow(version) {
                return Ok(None);
            }
            let fixed = index == Some(0) || index.is_none() && source.is_none();
            if fixed {
                if self.force {
                    return Ok(None);
                }
                return Err(format!("{}, and this is {version}", explain(&wants)));
            }
        }
        let from = repository
            .map(|(_, repository)| repository.clone())
            .or(source.filter(|source| super::packages::valid_repository(source)));
        let mut problem = None;
        if let Some(from) = &from {
            match newest_release(Family::Package, from, &allow) {
                Ok(Some(release)) => {
                    let fetched = fetch_release(Family::Package, from, &release)?;
                    return self.add(fetched, name).map(Some);
                }
                Ok(None) => {
                    problem = Some(format!("no version suits all: {}", explain(&wants)));
                }
                Err(error) => problem = Some(error),
            }
        }
        if let Some(kept) = library::newest(name, &allow)? {
            return self.add(kept, name).map(Some);
        }
        Err(problem.unwrap_or_else(|| {
            if library::versions(name).is_empty() {
                "it is not in your library, and nothing says where to get it".into()
            } else {
                format!("no version in your library suits all: {}", explain(&wants))
            }
        }))
    }

    fn install(&self) -> Result<(), String> {
        // In the project, so that putting it in place is a rename.
        let staging = self
            .root
            .join(".neolove")
            .join(format!("installing-{}", uuid::Uuid::new_v4()));
        let mut moved = Vec::new();
        let result = self.install_from(&staging, &mut moved);
        if result.is_err() {
            for (folder, old) in moved.into_iter().rev() {
                let _ = std::fs::remove_dir_all(&folder);
                if old.exists() {
                    let _ = std::fs::rename(&old, &folder);
                }
            }
        }
        let _ = std::fs::remove_dir_all(&staging);
        result
    }

    fn install_from(
        &self,
        staging: &Path,
        moved: &mut Vec<(PathBuf, PathBuf)>,
    ) -> Result<(), String> {
        let mut all_records = BTreeMap::new();
        for new in &self.new {
            let family = new.family;
            if !all_records.contains_key(family.folder()) {
                let parent = self.root.join(family.folder());
                std::fs::create_dir_all(&parent).map_err(at(&parent))?;
                all_records.insert(family.folder(), (family, records(self.root, family)?));
            }
        }
        for (index, new) in self.new.iter().enumerate() {
            let folder = staging.join(index.to_string());
            unpack(&new.package, &folder, new.family)?;
            let record = self.check(new, &folder)?;
            if let Some((_, records)) = all_records.get_mut(new.family.folder()) {
                records.insert(new.manifest.name.clone(), record);
            }
        }
        for (index, new) in self.new.iter().enumerate() {
            let folder = self.root.join(new.family.folder()).join(&new.manifest.name);
            let old = staging.join(format!("old-{index}"));
            if folder.exists() {
                std::fs::rename(&folder, &old).map_err(at(&folder))?;
            }
            moved.push((folder.clone(), old));
            std::fs::rename(staging.join(index.to_string()), &folder).map_err(at(&folder))?;
        }
        for (family, records) in all_records.values() {
            write_records(self.root, *family, records)?;
        }
        Ok(())
    }

    /// Whether `new`, unpacked in `folder`, can go into the project. Returns
    /// what to remember about it.
    fn check(&self, new: &Fetched, folder: &Path) -> Result<Record, String> {
        let (family, manifest) = (new.family, &new.manifest);
        let (name, noun) = (&manifest.name, family.noun());
        if let Some(reason) = manifest.unsupported() {
            return Err(reason);
        }
        let kind = crate::project_kind(self.root);
        if !self.force && !manifest.supports(kind.as_str()) {
            return Err(format!(
                "{name} is for {} projects, and this one is {}; use --force to install it anyway",
                manifest.kinds_text(),
                match kind.as_str() {
                    "2d" => "2D",
                    "3d" => "3D",
                    _ => "a native app",
                }
            ));
        }
        let place = self.root.join(family.folder()).join(name);
        let previous = records(self.root, family)?.remove(name);
        if place.exists() {
            let Some(previous) = &previous else {
                return Err(format!(
                    "{}/{name} is a {noun} written in this project; move it away to install another with its name",
                    family.folder()
                ));
            };
            let local = |source: &str| source.starts_with("./");
            if previous.source != new.source
                && !(local(&previous.source) && local(&new.source))
                && !self.force
            {
                return Err(format!(
                    "{name} is already installed from {}, and this one is from {}; remove it first, or use --force",
                    previous.source, new.source
                ));
            }
            let current = Plugin {
                family,
                manifest: manifest.clone(),
                folder: place.clone(),
                record: Some(previous.clone()),
            };
            if !self.force && changed(&current) {
                return Err(format!(
                    "files in {}/{name} were changed after it was installed; use --force to replace them",
                    family.folder()
                ));
            }
        }
        if !self.force
            && let Some(clash) = clashes::find(self.root, &place, folder)
        {
            return Err(format!("{name} can't be used here: {clash}"));
        }
        Ok(Record {
            source: new.source.clone(),
            sha256: sha256(&new.package),
            files: fingerprint(folder)?,
            disabled: previous.is_some_and(|previous| previous.disabled),
            automatic: new.automatic,
        })
    }
}
