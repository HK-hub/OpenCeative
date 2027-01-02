//! AppContainer：创建/复用配置文件，授予目录 ACL，并以低权限令牌启动子进程。

use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeriveAppContainerSidFromAppContainerName,
};
use windows_sys::Win32::Security::{FreeSid, GetLengthSid, PSID, SECURITY_CAPABILITIES};
use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE};
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
    GetExitCodeProcess, InitializeProcThreadAttributeList,
    PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, PROCESS_INFORMATION, STARTF_USESTDHANDLES,
    STARTUPINFOEXW, UpdateProcThreadAttribute, WaitForSingleObject,
};

use super::profile_lock::ProfileInitLock;

/// 固定的 AppContainer 配置文件名称；同机所有沙箱进程共享该容器。
pub const PROFILE_NAME: &str = "OpenCreative.Sandbox.v1";
const INFINITE: u32 = 0xFFFF_FFFF;
const STILL_ACTIVE: u32 = 259;
const PROFILE_ALREADY_EXISTS: i32 = 0x8007_00B7_u32 as i32;

/// AppContainer 操作失败。
#[derive(Debug, thiserror::Error)]
pub enum AppContainerError {
    /// 配置文件创建或 SID 派生失败。
    #[error("AppContainer 配置文件不可用：{0}")]
    Profile(String),
    /// 目录授权失败。
    #[error("AppContainer 目录授权失败：{0}")]
    Grant(String),
    /// 子进程启动或等待失败。
    #[error("AppContainer 子进程失败：{0}")]
    Spawn(String),
}

/// AppContainer SID 所有者；析构时释放 API 分配的 SID。
pub struct ProfileSid {
    raw: PSID,
}

impl ProfileSid {
    /// 返回 SID 指针，供 `SECURITY_CAPABILITIES` 与 ACL 使用。
    pub fn as_ptr(&self) -> PSID {
        self.raw
    }

    /// 返回 SID 字节（自相对结构），用于转字符串。
    pub fn bytes(&self) -> &[u8] {
        // SAFETY: raw 由 AppContainer API 返回且长度由 GetLengthSid 给出。
        unsafe {
            let length = GetLengthSid(self.raw) as usize;
            std::slice::from_raw_parts(self.raw.cast::<u8>(), length)
        }
    }
}

impl Drop for ProfileSid {
    fn drop(&mut self) {
        // SAFETY: raw 由 AppContainer API 分配，Drop 只执行一次。
        unsafe {
            FreeSid(self.raw);
        }
    }
}

/// 确保配置文件存在并返回持有 SID 的守卫。
pub fn ensure_profile() -> Result<ProfileSid, AppContainerError> {
    let _lock = ProfileInitLock::acquire().map_err(AppContainerError::Profile)?;
    let name = wide(PROFILE_NAME);
    let description = wide("OpenCreative sandbox profile");
    let mut sid: PSID = std::ptr::null_mut();
    // 先创建配置文件：`DeriveAppContainerSidFromAppContainerName` 只按名字计算 SID，
    // 不保证配置文件存在；缺 profile 时 CreateProcess 会返回 ERROR_FILE_NOT_FOUND。
    // SAFETY: 名称与输出指针有效；空 capabilities 表示不授予额外能力。
    let hr = unsafe {
        CreateAppContainerProfile(
            name.as_ptr(),
            name.as_ptr(),
            description.as_ptr(),
            std::ptr::null(),
            0,
            &mut sid,
        )
    };
    if hr == PROFILE_ALREADY_EXISTS {
        // 跨进程锁保证此时 profile 已完成创建；仅该分支允许派生既有 profile 的 SID。
        // SAFETY: 名称与输出指针有效。
        let derived = unsafe { DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &mut sid) };
        if derived < 0 || sid.is_null() {
            return Err(AppContainerError::Profile(format!(
                "派生 SID 失败：HRESULT {derived:#x}"
            )));
        }
    } else if hr < 0 {
        // 其他失败不得用“派生成功”掩盖 profile 未创建的事实，必须 fail closed。
        return Err(AppContainerError::Profile(format!(
            "创建 profile 失败：HRESULT {hr:#x}"
        )));
    }
    if sid.is_null() {
        return Err(AppContainerError::Profile("SID 为空".to_owned()));
    }
    Ok(ProfileSid { raw: sid })
}

/// 把 SID 转成 `icacls` 可接受的字符串形式（`S-1-15-2-...`）。
pub fn sid_string(sid: &ProfileSid) -> Result<String, AppContainerError> {
    let mut raw: *mut u16 = std::ptr::null_mut();
    // SAFETY: SID 指针来自 ProfileSid，调用期间有效；输出指针有效。
    let ok = unsafe { ConvertSidToStringSidW(sid.as_ptr(), &mut raw) };
    if ok == 0 || raw.is_null() {
        return Err(AppContainerError::Profile("SID 转字符串失败".to_owned()));
    }
    let text = unsafe { wide_ptr_to_string(raw) };
    // SAFETY: ConvertSidToStringSidW 使用 LocalAlloc 分配，需用 LocalFree 释放。
    unsafe {
        windows_sys::Win32::Foundation::LocalFree(raw.cast());
    }
    Ok(text)
}

/// 用 `icacls` 把目录的修改权限授予 AppContainer SID（含继承）。
pub fn grant_directory(path: &Path, sid: &str) -> Result<(), AppContainerError> {
    let output = std::process::Command::new("icacls")
        .arg(path)
        .arg("/grant")
        .arg(format!("*{sid}:(OI)(CI)M"))
        .arg("/T")
        .arg("/C")
        .arg("/Q")
        .output()
        .map_err(|error| AppContainerError::Grant(error.to_string()))?;
    if !output.status.success() {
        return Err(AppContainerError::Grant(format!(
            "icacls 退出码 {:?}：{}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(())
}

/// 在 AppContainer 中启动子进程并等待其结束，返回退出码。
pub fn spawn_and_wait(
    sid: &ProfileSid,
    program: &str,
    args: &[String],
    cwd: &Path,
) -> Result<i32, AppContainerError> {
    let mut attribute_list = AttributeList::new()?;
    let mut capabilities = SECURITY_CAPABILITIES {
        AppContainerSid: sid.as_ptr(),
        Capabilities: std::ptr::null_mut(),
        CapabilityCount: 0,
        Reserved: 0,
    };
    attribute_list.set_security_capabilities(&mut capabilities)?;

    let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    // SAFETY: GetStdHandle 返回当前进程的标准句柄，可能为空但不会悬垂。
    startup.StartupInfo.hStdOutput = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
    // SAFETY: 同上。
    startup.StartupInfo.hStdError = unsafe { GetStdHandle(STD_ERROR_HANDLE) };
    startup.lpAttributeList = attribute_list.raw();

    let mut command_line = build_command_line(program, args);
    let directory = wide(&cwd.to_string_lossy());
    let mut process_info: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: STARTUPINFOEXW 以 STARTUPINFOW 开头，按 API 要求转换指针；
    // 命令行为可写缓冲，属性列表在调用期间保持有效。
    let created = unsafe {
        CreateProcessW(
            std::ptr::null(),
            command_line.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
            EXTENDED_STARTUPINFO_PRESENT,
            std::ptr::null(),
            directory.as_ptr(),
            std::ptr::from_ref(&startup).cast(),
            &mut process_info,
        )
    };
    if created == 0 {
        return Err(AppContainerError::Spawn(format!(
            "CreateProcessW 失败：{}",
            io::Error::last_os_error()
        )));
    }
    let wait = unsafe { WaitForSingleObject(process_info.hProcess, INFINITE) };
    if wait != WAIT_OBJECT_0 {
        close(process_info.hProcess, process_info.hThread);
        return Err(AppContainerError::Spawn("等待子进程失败".to_owned()));
    }
    let mut code: u32 = STILL_ACTIVE;
    // SAFETY: 进程句柄有效且进程已结束。
    let ok = unsafe { GetExitCodeProcess(process_info.hProcess, &mut code) };
    close(process_info.hProcess, process_info.hThread);
    if ok == 0 {
        return Err(AppContainerError::Spawn("读取退出码失败".to_owned()));
    }
    Ok(code as i32)
}

struct AttributeList {
    buffer: Vec<usize>,
    raw: *mut std::ffi::c_void,
    initialized: bool,
}

impl AttributeList {
    fn new() -> Result<Self, AppContainerError> {
        let mut size: usize = 0;
        // SAFETY: 首次调用只查询所需大小，空指针是文档允许的用法。
        unsafe {
            InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size);
        }
        if size == 0 {
            return Err(AppContainerError::Spawn("属性列表大小查询失败".to_owned()));
        }
        let words = size.div_ceil(std::mem::size_of::<usize>());
        let mut buffer = vec![0usize; words];
        let raw = buffer.as_mut_ptr().cast::<std::ffi::c_void>();
        // SAFETY: 缓冲区按 8 字节对齐且不小于查询到的大小。
        let ok = unsafe { InitializeProcThreadAttributeList(raw.cast(), 1, 0, &mut size) };
        if ok == 0 {
            return Err(AppContainerError::Spawn(format!(
                "属性列表初始化失败：{}",
                io::Error::last_os_error()
            )));
        }
        Ok(Self {
            buffer,
            raw,
            initialized: true,
        })
    }

    fn raw(&self) -> *mut std::ffi::c_void {
        debug_assert!(!self.buffer.is_empty());
        self.raw
    }

    fn set_security_capabilities(
        &mut self,
        capabilities: &mut SECURITY_CAPABILITIES,
    ) -> Result<(), AppContainerError> {
        // SAFETY: 属性列表已初始化；属性名与数据指针在调用期间有效。
        let ok = unsafe {
            UpdateProcThreadAttribute(
                self.raw.cast(),
                0,
                PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize,
                std::ptr::from_ref(capabilities).cast(),
                std::mem::size_of::<SECURITY_CAPABILITIES>(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        if ok == 0 {
            return Err(AppContainerError::Spawn(format!(
                "属性列表填充失败：{}",
                io::Error::last_os_error()
            )));
        }
        Ok(())
    }
}

impl Drop for AttributeList {
    fn drop(&mut self) {
        if self.initialized {
            // SAFETY: 只对已初始化的属性列表释放一次。
            unsafe {
                DeleteProcThreadAttributeList(self.raw.cast());
            }
        }
    }
}

fn build_command_line(program: &str, args: &[String]) -> Vec<u16> {
    let mut line = quote(program);
    for arg in args {
        line.push(' ');
        line.push_str(&quote(arg));
    }
    wide(&line)
}

fn quote(value: &str) -> String {
    if !value.is_empty() && !value.contains([' ', '\t', '"']) {
        return value.to_owned();
    }
    let escaped = value.replace('"', "\\\"");
    format!("\"{escaped}\"")
}

fn wide(value: &str) -> Vec<u16> {
    OsStr::new(value)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

unsafe fn wide_ptr_to_string(raw: *const u16) -> String {
    let mut length = 0usize;
    // SAFETY: 调用方保证 raw 是 NUL 结尾的宽字符串。
    while unsafe { *raw.add(length) } != 0 {
        length += 1;
    }
    // SAFETY: 已确定长度且指针非空。
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(raw, length) })
}

fn close(process: HANDLE, thread: HANDLE) {
    // SAFETY: 句柄由 CreateProcessW 输出且各关闭一次。
    unsafe {
        CloseHandle(process);
        CloseHandle(thread);
    }
}
