# rogrotate

一个用 Rust 编写的日志轮转工具，用于自动管理日志文件的大小和数量。

## 功能特性

- 🔍 **自动扫描**：根据配置的模式自动扫描日志文件
- 📏 **大小检测**：当日志文件超过指定大小时自动轮转
- 🔄 **智能轮转**：轮转时保持文件权限，并通知相关进程
- 🧹 **自动清理**：自动删除旧的轮转文件，只保留最新的 N 个
- 📝 **详细日志**：提供详细的执行日志，便于监控和调试
- ⚙️ **灵活配置**：通过 TOML 配置文件自定义所有参数

## 系统要求

- Linux 系统（需要 `fuser` 命令）
- Rust 1.70+ （用于编译）

### 安装 fuser

- **Debian/Ubuntu**: `sudo apt-get install psmisc`
- **CentOS/RHEL**: `sudo yum install psmisc`
- **macOS**: `fuser` 通常已预装

## 安装

### 从源码编译

```bash
# 克隆或下载项目
cd rogrotate

# 编译
cargo build --release

# 可执行文件位于 target/release/rogrotate
```

## 使用方法

### 基本用法

```bash
rogrotate -c /path/to/config.toml
```

或使用完整路径：

```bash
./target/release/rogrotate -c config.toml
```

### 命令行参数

- `-c, --config <CONFIG>`: 指定配置文件路径（必需）

## 配置文件格式

配置文件使用 TOML 格式，包含以下配置项：

### 配置项说明

| 配置项 | 类型 | 说明 | 示例 |
|--------|------|------|------|
| `log_patterns` | 字符串数组 | 日志文件模式列表，支持 glob 通配符 | `["/data/log/*/logrus.log"]` |
| `size_threshold` | 整数 | 文件大小阈值（字节），超过此大小的文件将被轮转 | `2147483648` (2GB) |
| `keep_rotated_logs` | 整数 | 保留的轮转日志文件数量 | `5` |

### 配置文件示例

```toml
# 日志轮转配置文件

# 日志文件模式列表（支持glob通配符）
log_patterns = [
    "/data/log/*/logrus.log",
    "/data/log/*/panic.log",
    "/data/log/*/logrus.warn.log",
    "/data/log/*/logrus.error.log",
    "/data/log/*/logrus.fatal.log",
    "/data/log/*/logrus.panic.log",
]

# 文件大小阈值（字节），超过此大小的文件将被轮转
# 2GB = 2 * 1024 * 1024 * 1024
size_threshold = 2147483648

# 保留的轮转日志文件数量（保留最新的N个，删除更旧的）
keep_rotated_logs = 5
```

### 配置项详解

#### log_patterns

支持 glob 通配符模式，例如：
- `/data/log/*/logrus.log` - 匹配 `/data/log/` 下所有子目录中的 `logrus.log`
- `/var/log/app/*.log` - 匹配 `/var/log/app/` 目录下所有 `.log` 文件
- `/home/user/logs/app.log` - 匹配特定文件

#### size_threshold

文件大小阈值，单位为字节。常用值：
- 1GB = `1073741824`
- 2GB = `2147483648`
- 5GB = `5368709120`

#### keep_rotated_logs

保留的轮转文件数量。例如设置为 `5`，则只保留最新的 5 个轮转文件，更旧的会被自动删除。

## 工作原理

1. **扫描阶段**：根据配置的 `log_patterns` 扫描所有匹配的日志文件
2. **大小检查**：检查每个文件的大小是否超过 `size_threshold`
3. **文件轮转**：对于超过阈值的文件：
   - 查找打开该文件的进程 PID
   - 将原文件重命名为带时间戳的新文件（格式：`原文件名-YYYY-MM-DDTHH-MM-SS.扩展名`）
   - 创建新的空文件，保持原文件的权限
   - **立即向相关进程发送 USR1 信号**，通知进程重新打开日志文件
4. **清理旧文件**：删除超过 `keep_rotated_logs` 数量的旧轮转文件

## 轮转文件命名规则

轮转后的文件命名格式：
- 有扩展名：`原文件名-YYYY-MM-DDTHH-MM-SS.扩展名`
  - 例如：`logrus.log` → `logrus-2024-01-14T15-30-45.log`
- 无扩展名：`原文件名-YYYY-MM-DDTHH-MM-SS`
  - 例如：`applog` → `applog-2024-01-14T15-30-45`

## 输出示例

```
[2024-01-14 15:30:45] INFO: 开始扫描日志文件...
[2024-01-14 15:30:45] INFO: 轮转文件: /data/log/app/logrus.log -> /data/log/app/logrus-2024-01-14T15-30-45.log
[2024-01-14 15:30:45] INFO: 已创建新的日志文件: /data/log/app/logrus.log
[2024-01-14 15:30:45] INFO: 已向进程 1234 发送 USR1 信号
[2024-01-14 15:30:45] INFO: 发现 6 个轮转文件，保留最新的 5 个
[2024-01-14 15:30:45] INFO: 已删除 1 个旧的轮转文件
[2024-01-14 15:30:45] INFO: 扫描完成，共轮转了 1 个文件
```

## 定时任务配置

建议使用 cron 定时执行日志轮转，例如每小时执行一次：

```bash
# 编辑 crontab
crontab -e

# 添加以下行（每小时的第 0 分钟执行）
0 * * * * /path/to/rogrotate -c /path/to/config.toml >> /var/log/rogrotate.log 2>&1
```

## 注意事项

1. **权限要求**：程序需要对日志文件所在目录有读写权限
2. **进程信号**：程序会向打开日志文件的进程发送 USR1 信号，确保应用程序正确处理该信号以重新打开日志文件
3. **fuser 命令**：程序启动时会检查 `fuser` 命令是否存在，如果不存在会直接退出
4. **文件锁定**：如果文件被其他进程锁定，轮转可能会失败，程序会记录错误但继续处理其他文件

## 故障排查

### fuser 命令未找到

```
[2024-01-14 15:30:45] ERROR: fuser 命令未找到，请确保已安装 psmisc 包（Linux）或 fuser 工具
```

**解决方法**：安装 `psmisc` 包（见"系统要求"部分）

### 配置文件读取失败

```
[2024-01-14 15:30:45] ERROR: 读取配置文件失败: config.toml: No such file or directory
```

**解决方法**：检查配置文件路径是否正确，文件是否存在

### 权限不足

如果遇到权限错误，确保：
- 程序对日志文件目录有读取权限
- 程序对日志文件目录有写入权限（用于创建新文件和删除旧文件）

## 许可证

本项目采用 MIT 许可证。

## 贡献

欢迎提交 Issue 和 Pull Request！
