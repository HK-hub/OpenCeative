//! AppContainer 配置文件初始化的跨进程互斥锁。
//!
//! 同一 profile 并发首启时，`CreateAppContainerProfile` 可能返回竞态错误；
//! 仅派生 SID 并不能证明 profile 已创建完成。本锁把创建/派生临界区串行化。

use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{
    CreateMutexW, INFINITE, ReleaseMutex, WaitForSingleObject,
};

const PROFILE_INIT_MUTEX_NAME: &str = r"Local\OpenCreative.Sandbox.ProfileInit.v1";

/// profile 初始化互斥锁守卫；成功等待后持有锁，Drop 时释放并关闭句柄。
pub(crate) struct ProfileInitLock {
    handle: HANDLE,
}

impl ProfileInitLock {
    /// 获取跨进程锁；等待失败或创建句柄失败时 fail closed。
    pub(crate) fn acquire() -> Result<Self, String> {
        let name = wide(PROFILE_INIT_MUTEX_NAME);
        // SAFETY: 名称是有效的 NUL 结尾宽字符串；空安全属性与初始未持有状态合法。
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if handle.is_null() {
            return Err(format!(
                "创建 AppContainer 初始化互斥锁失败：{}",
                io::Error::last_os_error()
            ));
        }
        // SAFETY: handle 是刚创建的有效互斥锁句柄；INFINITE 等待直到获得锁。
        let wait = unsafe { WaitForSingleObject(handle, INFINITE) };
        if wait != WAIT_OBJECT_0 && wait != WAIT_ABANDONED {
            let error = io::Error::last_os_error();
            // SAFETY: 等待失败时尚未拥有锁，直接关闭句柄即可。
            unsafe {
                CloseHandle(handle);
            }
            return Err(format!("等待 AppContainer 初始化互斥锁失败：{error}"));
        }
        Ok(Self { handle })
    }
}

impl Drop for ProfileInitLock {
    fn drop(&mut self) {
        // SAFETY: 守卫只在成功获得所有权后构造，此处释放一次并关闭句柄。
        unsafe {
            ReleaseMutex(self.handle);
            CloseHandle(self.handle);
        }
    }
}

fn wide(value: &str) -> Vec<u16> {
    OsStr::new(value)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}
