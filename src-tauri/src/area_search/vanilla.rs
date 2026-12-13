use super::{Point, pose::R};
use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Duration,
};
pub(super) struct Vanilla {
    child: Child,
    lines: mpsc::Receiver<String>,
    dir: PathBuf,
}
impl Drop for Vanilla {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}
impl Vanilla {
    pub fn launch(seed: i64) -> Result<Self, String> {
        let home = env::var_os("HOME")
            .or_else(|| env::var_os("USERPROFILE"))
            .ok_or("Home directory unavailable.")?;
        let root = env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(home))
            .join(".minecraft");
        let base = root.join("versions/1.21.3");
        let missing = "Vanilla terrain needs the default Java Edition 1.21.3 installation and JDK 21. Choose Deep for approximate terrain.";
        let manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(base.join("1.21.3.json")).map_err(|_| missing)?)
                .map_err(|_| missing)?;
        let client = base.join("1.21.3.jar");
        if !client.is_file()
            || manifest["downloads"]["client"]["sha1"] != "6f67d19b4467240639cb2c368ffd4b94ba889705"
        {
            return Err(missing.into());
        }
        let mut paths = vec![client];
        for lib in manifest["libraries"].as_array().ok_or(missing)? {
            if let Some(rel) = lib["downloads"]["artifact"]["path"].as_str() {
                if rel.contains("natives-")
                    || !std::path::Path::new(rel)
                        .components()
                        .all(|c| matches!(c, std::path::Component::Normal(_)))
                {
                    continue;
                }
                let path = root.join("libraries").join(rel);
                if path.is_file() {
                    paths.push(path);
                }
            }
        }
        let cp = env::join_paths(paths).map_err(|_| missing)?;
        let dir = env::temp_dir().join(format!(
            "locator-noise-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir(&dir).map_err(|e| e.to_string())?;
        let start = || -> std::io::Result<Child> {
            fs::write(
                dir.join("LocatorHeight.java"),
                include_str!("../LocatorHeight.java"),
            )?;
            Command::new("java")
                .current_dir(&dir)
                .args(["-XX:ActiveProcessorCount=2", "-Xmx768m", "-cp"])
                .arg(cp)
                .arg("LocatorHeight.java")
                .arg(seed.to_string())
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
        };
        let mut child = start().map_err(|e| {
            let _ = fs::remove_dir_all(&dir);
            format!("{missing} {e}")
        })?;
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if (line.starts_with("HEIGHT ") || line.starts_with("SHORE "))
                    && tx.send(line).is_err()
                {
                    break;
                }
            }
        });
        Ok(Self { child, lines, dir })
    }
    pub fn sample(&mut self, p: Point) -> Result<Vec<f32>, String> {
        let err = "Java terrain failed. Check the default 1.21.3 installation and Java 21 JDK, or choose Deep.";
        writeln!(
            self.child.stdin.as_mut().unwrap(),
            "{} {} {} 4",
            p.x,
            p.z,
            R
        )
        .map_err(|_| err)?;
        let start = std::time::Instant::now();
        loop {
            super::check_cancel()?;
            match self.lines.recv_timeout(Duration::from_millis(200)) {
                Ok(line) => {
                    let h: Vec<_> = line
                        .split_whitespace()
                        .skip(1)
                        .filter_map(|s| s.parse::<i32>().ok())
                        .filter(|v| (-65..=319).contains(v))
                        .map(|v| v as f32)
                        .collect();
                    if h.len() != 193 * 193 {
                        return Err(err.into());
                    }
                    return Ok(h);
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(err.into()),
                _ if start.elapsed().as_secs() > 120 => return Err(
                    "Java terrain exceeded two minutes per grid. Choose Deep or a smaller search."
                        .into(),
                ),
                _ => {}
            }
        }
    }
}

impl Vanilla {
    pub fn shore(&mut self, points: &[(i32, i32)]) -> Result<Vec<bool>, String> {
        use std::fmt::Write as _;
        if points.is_empty() {
            return Ok(vec![]);
        }
        let mut line = String::from("SHORE");
        for (x, z) in points {
            write!(line, " {x} {z}").unwrap();
        }
        writeln!(self.child.stdin.as_mut().unwrap(), "{line}").map_err(|e| e.to_string())?;
        let start = std::time::Instant::now();
        loop {
            super::check_cancel()?;
            match self.lines.recv_timeout(Duration::from_millis(200)) {
                Ok(reply) if reply.starts_with("SHORE ") && reply.len() == points.len() + 6 => {
                    return Ok(reply.as_bytes()[6..].iter().map(|&v| v == b'1').collect());
                }
                Err(mpsc::RecvTimeoutError::Timeout) if start.elapsed().as_secs() < 120 => continue,
                _ => return Err("Java shoreline worker returned no usable contour.".into()),
            }
        }
    }
}
