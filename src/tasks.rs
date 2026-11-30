use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

const MAX_TASK_LOG_BYTES: usize = 128 * 1024;

pub struct BgTask {
    pub id: usize,
    pub command: String,
    pub cwd: String,
    child: Option<Child>,
    pub exit_code: Option<i32>,
    output: Arc<Mutex<String>>,
}

pub struct TaskManager {
    next_id: usize,
    tasks: Vec<BgTask>,
}

impl Default for TaskManager {
    fn default() -> Self {
        Self::new()
    }
}

fn spawn_pipe_reader<R: Read + Send + 'static>(mut reader: R, buf: Arc<Mutex<String>>) {
    std::thread::spawn(move || {
        let mut chunk = [0u8; 4096];
        loop {
            match reader.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let text = String::from_utf8_lossy(&chunk[..n]);
                    if let Ok(mut guard) = buf.lock() {
                        if guard.len() < MAX_TASK_LOG_BYTES {
                            guard.push_str(&text);
                        }
                    }
                }
            }
        }
    });
}

impl TaskManager {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            tasks: Vec::new(),
        }
    }

    pub fn spawn(&mut self, command: &str, cwd: &Path, shell: &str) -> Result<usize, String> {
        let mut child = Command::new(shell)
            .arg("-c")
            .arg(command)
            .current_dir(cwd)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed to spawn background task: {}", e))?;

        let output = Arc::new(Mutex::new(String::new()));
        if let Some(stdout) = child.stdout.take() {
            spawn_pipe_reader(stdout, Arc::clone(&output));
        }
        if let Some(stderr) = child.stderr.take() {
            spawn_pipe_reader(stderr, Arc::clone(&output));
        }

        let id = self.next_id;
        self.next_id += 1;
        self.tasks.push(BgTask {
            id,
            command: command.to_string(),
            cwd: cwd.display().to_string(),
            child: Some(child),
            exit_code: None,
            output,
        });
        Ok(id)
    }

    pub fn refresh(&mut self) {
        for task in &mut self.tasks {
            if task.exit_code.is_some() {
                continue;
            }
            if let Some(child) = task.child.as_mut() {
                if let Ok(Some(status)) = child.try_wait() {
                    task.exit_code = Some(status.code().unwrap_or(1));
                    task.child = None;
                }
            }
        }
    }

    pub fn list(&mut self) -> Vec<(usize, String, Option<i32>, String)> {
        self.refresh();
        self.tasks
            .iter()
            .map(|t| (t.id, t.command.clone(), t.exit_code, t.cwd.clone()))
            .collect()
    }

    pub fn running_count(&mut self) -> usize {
        self.refresh();
        self.tasks.iter().filter(|t| t.exit_code.is_none()).count()
    }

    pub fn output(&mut self, id: usize) -> Result<(Option<i32>, String), String> {
        self.refresh();
        let task = self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .ok_or_else(|| format!("Unknown task id: {}", id))?;
        let text = task
            .output
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        Ok((task.exit_code, text))
    }

    pub fn kill(&mut self, id: usize) -> Result<String, String> {
        self.refresh();
        let task = self
            .tasks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or_else(|| format!("Unknown task id: {}", id))?;
        if let Some(code) = task.exit_code {
            return Err(format!("Task #{} already exited ({})", id, code));
        }
        if let Some(mut child) = task.child.take() {
            let _ = child.kill();
            let _ = child.wait();
            task.exit_code = Some(137);
            return Ok(format!("Killed background task #{}: {}", id, task.command));
        }
        Err(format!("Task #{} is not running", id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tempfile::tempdir;

    #[test]
    fn spawns_background_task_and_captures_output() {
        let tmp = tempdir().unwrap();
        let mut mgr = TaskManager::new();
        let id = mgr.spawn("echo hello_bg", tmp.path(), "/bin/sh").unwrap();
        assert_eq!(id, 1);

        let mut captured = String::new();
        let mut done = false;
        for _ in 0..30 {
            let (code, out) = mgr.output(id).unwrap();
            captured = out;
            if code == Some(0) {
                done = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(done);
        assert!(captured.contains("hello_bg"));
    }

    #[test]
    fn kills_running_background_task() {
        let tmp = tempdir().unwrap();
        let mut mgr = TaskManager::new();
        let id = mgr.spawn("sleep 30", tmp.path(), "/bin/sh").unwrap();
        let msg = mgr.kill(id).unwrap();
        assert!(msg.contains("Killed background task #1"));
        let list = mgr.list();
        assert_eq!(list[0].2, Some(137));
    }
}
