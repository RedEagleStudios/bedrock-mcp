use std::{
    env,
    path::{Path, PathBuf},
};

use crate::{
    error::{Error, Result},
    platform,
};

pub const GAME_EXE: &str = "minecraft.windows.exe";

#[derive(Clone, Debug)]
pub struct Install {
    pub profile: PathBuf,
    pub prefix: PathBuf,
}

impl Install {
    pub fn agent_dir(&self) -> PathBuf {
        self.profile.join("agent")
    }
}

pub fn windows_artifact(name: &str) -> Result<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(dir) = env::var_os("BEDROCK_MCP_WINDOWS_DIR").filter(|dir| !dir.is_empty()) {
        dirs.push(PathBuf::from(dir));
    }
    if let Some(exe_dir) = env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        let builds = platform::ARTIFACT_DIRS.iter().map(|dir| exe_dir.join(dir));
        dirs.extend(std::iter::once(exe_dir.clone()).chain(builds));
    }
    find_artifact(name, &dirs)
}

fn find_artifact(name: &str, dirs: &[PathBuf]) -> Result<PathBuf> {
    dirs.iter()
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
        .ok_or_else(|| {
            let searched: Vec<_> = dirs.iter().map(|dir| dir.display().to_string()).collect();
            Error::msg(format!(
                "{name} is missing; {} or set BEDROCK_MCP_WINDOWS_DIR. Searched: {}",
                platform::BUILD_HINT,
                searched.join(", ")
            ))
        })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn artifacts_are_taken_from_the_first_directory_that_has_them() {
        let temp = crate::testdir::TestDir::new("artifacts");
        let (first, second) = (temp.path().join("a"), temp.path().join("b"));
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        fs::write(second.join("x.dll"), b"").unwrap();
        assert_eq!(
            find_artifact("x.dll", &[first.clone(), second.clone()]).unwrap(),
            second.join("x.dll")
        );
        fs::write(first.join("x.dll"), b"").unwrap();
        assert_eq!(
            find_artifact("x.dll", &[first.clone(), second]).unwrap(),
            first.join("x.dll")
        );
        assert!(find_artifact("y.exe", &[first]).is_err());
    }
}
