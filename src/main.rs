use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use chrono::Local;
use clap::Parser;
use glob::glob;
use nix::sys::signal::{self, Signal};
use nix::unistd::Pid;
use serde::Deserialize;

// 配置结构体
#[derive(Debug, Deserialize)]
struct Config {
    log_patterns: Vec<String>,
    size_threshold: u64,
    keep_rotated_logs: usize,
}

// 命令行参数
#[derive(Parser, Debug)]
#[command(name = "rogrotate")]
#[command(about = "日志轮转工具", long_about = None)]
struct Args {
    /// 配置文件路径
    #[arg(short = 'c', long = "config", required = true)]
    config: PathBuf,
}

// 日志函数
fn log_info(message: &str) {
    let timestamp = Local::now().format("%Y-%m-%d %H:%M:%S");
    println!("[{}] INFO: {}", timestamp, message);
    io::stdout().flush().unwrap();
}

fn log_error(message: &str) {
    let timestamp = Local::now().format("%Y-%m-%d %H:%M:%S");
    eprintln!("[{}] ERROR: {}", timestamp, message);
    io::stderr().flush().unwrap();
}

// 检查 fuser 命令是否存在
fn check_fuser_command() -> Result<(), Box<dyn std::error::Error>> {
    // 使用 which 命令查找 fuser（跨平台兼容）
    let which_output = Command::new("which")
        .arg("fuser")
        .output();
    
    match which_output {
        Ok(result) => {
            if result.status.success() {
                // which 命令成功，说明找到了 fuser
                Ok(())
            } else {
                // which 命令失败，尝试直接执行 fuser 来确认
                // 某些系统可能没有 which 命令，但可能有 fuser
                let fuser_test = Command::new("fuser")
                    .arg("/")
                    .output();
                
                match fuser_test {
                    Ok(_) => Ok(()), // 能执行就说明存在
                    Err(e) => {
                        if e.kind() == io::ErrorKind::NotFound {
                            Err("fuser 命令未找到，请确保已安装 psmisc 包（Linux）或 fuser 工具".into())
                        } else {
                            // 其他错误（如权限问题）也认为命令存在
                            Ok(())
                        }
                    }
                }
            }
        }
        Err(_) => {
            // which 命令不存在，直接尝试执行 fuser
            let fuser_test = Command::new("fuser")
                .arg("/")
                .output();
            
            match fuser_test {
                Ok(_) => Ok(()), // 能执行就说明存在
                Err(e) => {
                    if e.kind() == io::ErrorKind::NotFound {
                        Err("fuser 命令未找到，请确保已安装 psmisc 包（Linux）或 fuser 工具".into())
                    } else {
                        // 其他错误也认为命令存在（可能是权限问题等）
                        Ok(())
                    }
                }
            }
        }
    }
}

// 读取配置文件
fn load_config(config_path: &Path) -> Result<Config, Box<dyn std::error::Error>> {
    let config_content = fs::read_to_string(config_path)?;
    let config: Config = toml::from_str(&config_content)?;
    Ok(config)
}

// 查找打开指定文件的进程PID
fn find_pids_using_file(file_path: &Path) -> Vec<u32> {
    let mut pids = Vec::new();
    
    // 使用fuser命令查找打开文件的进程
    if let Ok(output) = Command::new("fuser")
        .arg(file_path.as_os_str())
        .output()
    {
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            // fuser输出格式: PID[字母] 或 PID，提取数字部分
            for entry in stdout.split_whitespace() {
                // 提取PID（去掉可能的字母后缀，如 'm', 'c' 等）
                let pid_str: String = entry.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                
                if let Ok(pid) = pid_str.parse::<u32>() {
                    pids.push(pid);
                }
            }
        }
    }
    
    pids
}

// 清理旧的轮转日志文件
fn cleanup_old_rotated_logs(original_file: &Path, keep_rotated_logs: usize) -> io::Result<()> {
    let dir = original_file.parent().unwrap_or(Path::new("."));
    let filename = original_file.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    
    // 分离文件名和扩展名
    let (name_without_ext, extension) = if let Some(dot_pos) = filename.rfind('.') {
        (&filename[..dot_pos], Some(&filename[dot_pos + 1..]))
    } else {
        (filename, None)
    };
    
    // 查找所有匹配的轮转文件
    let mut rotated_files: Vec<(PathBuf, u64)> = Vec::new();
    
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                // 简单的模式匹配（检查是否符合时间戳格式）
                if name.starts_with(&format!("{}-", name_without_ext)) {
                    // 检查是否符合时间戳格式: YYYY-MM-DDTHH-MM-SS
                    let suffix = if let Some(ext) = extension {
                        if name.ends_with(&format!(".{}", ext)) {
                            &name[name_without_ext.len() + 1..name.len() - ext.len() - 1]
                        } else {
                            continue;
                        }
                    } else {
                        &name[name_without_ext.len() + 1..]
                    };
                    
                    // 验证时间戳格式: YYYY-MM-DDTHH-MM-SS (19个字符)
                    // 格式: 2024-01-01T12-30-45
                    if suffix.len() == 19 {
                        let chars: Vec<char> = suffix.chars().collect();
                        let is_valid = chars[4] == '-' 
                            && chars[7] == '-' 
                            && chars[10] == 'T'
                            && chars[13] == '-'
                            && chars[16] == '-'
                            && chars[0..4].iter().all(|c| c.is_ascii_digit())
                            && chars[5..7].iter().all(|c| c.is_ascii_digit())
                            && chars[8..10].iter().all(|c| c.is_ascii_digit())
                            && chars[11..13].iter().all(|c| c.is_ascii_digit())
                            && chars[14..16].iter().all(|c| c.is_ascii_digit())
                            && chars[17..19].iter().all(|c| c.is_ascii_digit());
                        
                        if is_valid {
                            // 获取文件修改时间
                            if let Ok(metadata) = fs::metadata(&path) {
                                if let Ok(modified) = metadata.modified() {
                                    let timestamp = modified
                                        .duration_since(std::time::UNIX_EPOCH)
                                        .unwrap()
                                        .as_secs();
                                    rotated_files.push((path, timestamp));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    
    // 按修改时间排序（最老的在前）
    rotated_files.sort_by_key(|(_, timestamp)| *timestamp);
    
    let file_count = rotated_files.len();
    
    // 如果轮转文件数量不超过保留数量，直接返回
    if file_count <= keep_rotated_logs || file_count == 0 {
        return Ok(());
    }
    
    log_info(&format!("发现 {} 个轮转文件，保留最新的 {} 个", file_count, keep_rotated_logs));
    
    // 计算需要删除的文件数量
    let files_to_delete = file_count - keep_rotated_logs;
    
    // 删除最老的文件
    let mut deleted_count = 0;
    for (file_path, _) in rotated_files.iter().take(files_to_delete) {
        if let Err(e) = fs::remove_file(file_path) {
            log_error(&format!("无法删除文件: {}: {}", file_path.display(), e));
        } else {
            deleted_count += 1;
        }
    }
    
    if deleted_count > 0 {
        log_info(&format!("已删除 {} 个旧的轮转文件", deleted_count));
    }
    
    Ok(())
}

// 轮转单个日志文件
// 返回 (是否成功轮转, 需要发送信号的PID列表)
fn rotate_log_file(file_path: &Path) -> io::Result<(bool, Vec<u32>)> {
    // 检查文件是否存在
    if !file_path.exists() || !file_path.is_file() {
        return Ok((false, Vec::new()));
    }
    
    // 步骤1: 查找打开该文件的进程PID
    let pids = find_pids_using_file(file_path);
    
    // 步骤2: 生成时间戳格式的新文件名
    let dir = file_path.parent().unwrap_or(Path::new("."));
    let filename = file_path.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    
    // 分离文件名和扩展名
    let (name_without_ext, extension) = if let Some(dot_pos) = filename.rfind('.') {
        (&filename[..dot_pos], Some(&filename[dot_pos + 1..]))
    } else {
        (filename, None)
    };
    
    // 生成时间戳
    let timestamp = Local::now().format("%Y-%m-%dT%H-%M-%S");
    
    // 构建新的文件名
    let new_filename = if let Some(ext) = extension {
        format!("{}-{}.{}", name_without_ext, timestamp, ext)
    } else {
        format!("{}-{}", name_without_ext, timestamp)
    };
    
    let new_file_path = dir.join(&new_filename);
    
    log_info(&format!("轮转文件: {} -> {}", file_path.display(), new_file_path.display()));
    
    // 获取原文件的权限
    let old_perms = fs::metadata(file_path)
        .ok()
        .map(|m| m.permissions().mode());
    
    // 重命名文件
    fs::rename(file_path, &new_file_path)?;
    
    // 创建新的空文件，保持相同的权限
    fs::File::create(file_path)?;
    if let Some(perms) = old_perms {
        if let Ok(metadata) = fs::metadata(&new_file_path) {
            let mut new_perms = metadata.permissions();
            new_perms.set_mode(perms);
            fs::set_permissions(file_path, new_perms).ok();
        }
    }
    
    log_info(&format!("已创建新的日志文件: {}", file_path.display()));
    
    // 返回PID列表，不在这里发送信号
    Ok((true, pids))
}

// 展开glob模式并查找符合条件的文件
fn find_files_matching_pattern(pattern: &str, size_threshold: u64) -> Vec<PathBuf> {
    let mut files = Vec::new();
    
    // 使用glob展开模式
    if let Ok(entries) = glob(pattern) {
        for entry in entries.flatten() {
            if entry.is_file() {
                // 检查文件大小
                if let Ok(metadata) = fs::metadata(&entry) {
                    if metadata.len() > size_threshold {
                        files.push(entry);
                    }
                }
            }
        }
    }
    
    files
}

// 主函数
fn main() {
    // 解析命令行参数
    let args = Args::parse();
    
    // 检查 fuser 命令是否存在
    if let Err(e) = check_fuser_command() {
        log_error(&format!("{}", e));
        std::process::exit(1);
    }
    
    // 读取配置文件
    let config = match load_config(&args.config) {
        Ok(config) => config,
        Err(e) => {
            log_error(&format!("读取配置文件失败: {}: {}", args.config.display(), e));
            std::process::exit(1);
        }
    };
    
    log_info("开始扫描日志文件...");
    
    let mut total_rotated = 0;
    let mut all_pids: Vec<u32> = Vec::new();
    
    // 遍历所有日志文件模式
    for pattern in &config.log_patterns {
        // 查找匹配的文件
        let files = find_files_matching_pattern(pattern, config.size_threshold);
        
        for file in files {
            match rotate_log_file(&file) {
                Ok((true, pids)) => {
                    total_rotated += 1;
                    // 收集需要发送信号的PID
                    all_pids.extend(pids);
                    // 只在轮转后才清理旧文件
                    if let Err(e) = cleanup_old_rotated_logs(&file, config.keep_rotated_logs) {
                        log_error(&format!("清理旧文件时出错: {}: {}", file.display(), e));
                    }
                }
                Ok((false, _)) => {
                    // 文件不存在或不是文件，跳过
                }
                Err(e) => {
                    log_error(&format!("轮转文件失败: {}: {}", file.display(), e));
                }
            }
        }
    }
    
    log_info(&format!("扫描完成，共轮转了 {} 个文件", total_rotated));
    
    // 在所有文件轮转完成后，对PID进行去重并发送信号
    if !all_pids.is_empty() {
        // 使用 HashSet 进行去重
        use std::collections::HashSet;
        let unique_pids: HashSet<u32> = all_pids.into_iter().collect();
        
        // 将去重后的PID排序以便打印
        let mut sorted_pids: Vec<u32> = unique_pids.iter().copied().collect();
        sorted_pids.sort();
        
        log_info(&format!("准备向 {} 个进程发送 USR1 信号", sorted_pids.len()));
        log_info(&format!("需要发送信号的进程 PID: {:?}", sorted_pids));
        
        // 统一发送信号
        for pid in sorted_pids {
            let pid_nix = Pid::from_raw(pid as i32);
            if signal::kill(pid_nix, Signal::SIGUSR1).is_ok() {
                log_info(&format!("已向进程 {} 发送 USR1 信号", pid));
            } else {
                log_error(&format!("无法向进程 {} 发送 USR1 信号", pid));
            }
        }
    }
}
