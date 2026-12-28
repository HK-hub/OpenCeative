//! Job Object：`KILL_ON_JOB_CLOSE` 保证进程树随助手退出而收敛。

use std::io;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// Job Object 句柄所有者；析构时关闭句柄。
pub struct JobHandle(HANDLE);

impl JobHandle {
    /// 创建启用 `KILL_ON_JOB_CLOSE` 的匿名 Job Object。
    pub fn kill_on_close() -> io::Result<Self> {
        // SAFETY: 传入空名称与默认安全属性，CreateJobObjectW 在失败时返回空句柄。
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = Self(handle);
        job.set_kill_on_close()?;
        Ok(job)
    }

    /// 把当前进程加入 Job；此后创建的子进程自动继承该 Job。
    pub fn assign_current_process(&self) -> io::Result<()> {
        // SAFETY: 句柄由 Self 持有且有效；GetCurrentProcess 返回伪句柄，无需关闭。
        let assigned = unsafe { AssignProcessToJobObject(self.0, GetCurrentProcess()) };
        if assigned == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn set_kill_on_close(&self) -> io::Result<()> {
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: `info` 按 API 要求的类型与大小传入，指针在调用期间有效。
        let ok = unsafe {
            SetInformationJobObject(
                self.0,
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&info).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

impl Drop for JobHandle {
    fn drop(&mut self) {
        // SAFETY: 句柄由 Self 独占持有，Drop 只会执行一次。
        unsafe {
            CloseHandle(self.0);
        }
    }
}
