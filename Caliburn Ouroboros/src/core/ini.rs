//! INI files with the same rules the original account manager has for them.
use super::{Out, paths};
use std::path::Path;

#[derive(Default)]
pub struct Section { pub name: String, values: Vec<(String, String)> }

impl Section {
    pub fn get(&self, name: &str) -> Option<&str> { self.values.iter().find(|value| value.0 == name).map(|value| value.1.as_str()) }
    pub fn exists(&self, name: &str) -> bool { self.get(name).is_some() }
    pub fn clear(&mut self) { self.values.clear() }
    pub fn pairs(&self) -> &[(String, String)] { &self.values }

    /// An empty value removes the name.
    pub fn set(&mut self, name: &str, value: &str) {
        if value.trim().is_empty() { self.values.retain(|entry| entry.0 != name); return }

        match self.values.iter_mut().find(|entry| entry.0 == name) {
            Some(entry) => entry.1 = value.into(),
            None => self.values.push((name.into(), value.into())),
        }
    }
}

#[derive(Default)]
pub struct Ini { pub sections: Vec<Section> }

impl Ini {
    pub fn load(file: &Path) -> Out<Self> { Ok(Self::read(&paths::read_text(file)?)) }

    pub fn read(text: &str) -> Self {
        let mut ini = Ini::default();
        let mut current: Option<usize> = None;

        for line in text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with([';', '#'])) {
            if let Some(name) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) {
                let name = if name == "RBX Alt Manager" { "Roblox Account Manager" } else { name }; // its older name

                if !ini.sections.iter().any(|section| section.name == name) {
                    ini.sections.push(Section { name: name.into(), ..Default::default() });
                    current = Some(ini.sections.len() - 1);
                }
            } else if let Some(section) = current
                && let Some((name, value)) = line.trim_start_matches('=').split_once('=')
            {
                let value = value.trim_start_matches('=');
                if !value.is_empty() { ini.sections[section].set(name.trim(), value.trim()) }
            }
        }

        ini
    }

    /// The section with this name. It is made when it does not exist.
    pub fn section(&mut self, name: &str) -> &mut Section {
        let index = self.sections.iter().position(|section| section.name == name).unwrap_or_else(|| {
            self.sections.push(Section { name: name.into(), ..Default::default() });
            self.sections.len() - 1
        });
        &mut self.sections[index]
    }

    pub fn find(&self, section: &str, name: &str) -> Option<&str> { self.sections.iter().find(|entry| entry.name == section)?.get(name) }

    pub fn save(&self, file: &Path) -> Out {
        let mut text = String::new();

        for section in self.sections.iter().filter(|section| !section.values.is_empty()) {
            text += &format!("[{}]\r\n", section.name);
            for (name, value) in &section.values { text += &format!("{name}={value}\r\n") }
            text += "\r\n";
        }

        paths::write_safely(file, text.as_bytes())
    }
}
