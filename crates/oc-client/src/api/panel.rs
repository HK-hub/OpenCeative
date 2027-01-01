//! 会话面板数据（Todo / Task / Cron / Background）的类型化查询与控制方法。

use oc_protocol::{
    BackgroundKillParams, BackgroundKillResult, BackgroundListParams, BackgroundListResult,
    BackgroundOutputParams, BackgroundOutputResult, BackgroundTaskDto, CronControlParams,
    CronDeleteParams, CronDeleteResult, CronListParams, CronRunNowParams, CronRunNowResult,
    CronScheduleDto, CronScheduleResult, SessionIdParams, TaskDeleteParams, TaskDeleteResult,
    TaskItemDto, TaskListParams, TaskListResult, TodoItem, TodoListResult, methods,
};

use crate::client::CoreClient;
use crate::error::ClientError;

impl CoreClient {
    /// 列出会话待办清单。
    pub async fn list_todos(&self, session_id: &str) -> Result<Vec<TodoItem>, ClientError> {
        let result: TodoListResult = self
            .call(
                methods::TODO_LIST,
                &SessionIdParams {
                    session_id: session_id.to_owned(),
                },
            )
            .await?;
        Ok(result.items)
    }

    /// 列出会话任务板条目。
    pub async fn list_tasks(
        &self,
        session_id: &str,
        status: Option<&str>,
    ) -> Result<Vec<TaskItemDto>, ClientError> {
        let result: TaskListResult = self
            .call(
                methods::TASK_LIST,
                &TaskListParams {
                    session_id: session_id.to_owned(),
                    status: status.map(str::to_owned),
                },
            )
            .await?;
        Ok(result.tasks)
    }

    /// 删除任务板条目。
    pub async fn delete_task(
        &self,
        session_id: &str,
        task_id: &str,
    ) -> Result<TaskDeleteResult, ClientError> {
        self.call(
            methods::TASK_DELETE,
            &TaskDeleteParams {
                session_id: session_id.to_owned(),
                id: task_id.to_owned(),
            },
        )
        .await
    }

    /// 列出会话 Cron 定时任务。
    pub async fn list_crons(&self, session_id: &str) -> Result<Vec<CronScheduleDto>, ClientError> {
        let result: oc_protocol::CronListResult = self
            .call(
                methods::CRON_LIST,
                &CronListParams {
                    session_id: session_id.to_owned(),
                },
            )
            .await?;
        Ok(result.schedules)
    }

    /// 暂停 Cron 任务。
    pub async fn pause_cron(
        &self,
        session_id: &str,
        schedule_id: &str,
    ) -> Result<CronScheduleResult, ClientError> {
        self.call(
            methods::CRON_PAUSE,
            &CronControlParams {
                session_id: session_id.to_owned(),
                schedule_id: schedule_id.to_owned(),
            },
        )
        .await
    }

    /// 恢复 Cron 任务。
    pub async fn resume_cron(
        &self,
        session_id: &str,
        schedule_id: &str,
    ) -> Result<CronScheduleResult, ClientError> {
        self.call(
            methods::CRON_RESUME,
            &CronControlParams {
                session_id: session_id.to_owned(),
                schedule_id: schedule_id.to_owned(),
            },
        )
        .await
    }

    /// 立即触发一次 Cron 任务（需 controller 有效 epoch）。
    pub async fn run_cron_now(
        &self,
        session_id: &str,
        lease_epoch: u64,
        schedule_id: &str,
    ) -> Result<CronRunNowResult, ClientError> {
        self.call(
            methods::CRON_RUN_NOW,
            &CronRunNowParams {
                session_id: session_id.to_owned(),
                schedule_id: schedule_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
            },
        )
        .await
    }

    /// 删除 Cron 任务。
    pub async fn delete_cron(
        &self,
        session_id: &str,
        schedule_id: &str,
    ) -> Result<CronDeleteResult, ClientError> {
        self.call(
            methods::CRON_DELETE,
            &CronDeleteParams {
                session_id: session_id.to_owned(),
                schedule_id: schedule_id.to_owned(),
            },
        )
        .await
    }

    /// 列出会话后台任务。
    pub async fn list_background(
        &self,
        session_id: &str,
    ) -> Result<Vec<BackgroundTaskDto>, ClientError> {
        let result: BackgroundListResult = self
            .call(
                methods::BACKGROUND_LIST,
                &BackgroundListParams {
                    session_id: session_id.to_owned(),
                },
            )
            .await?;
        Ok(result.tasks)
    }

    /// 读取后台任务增量输出。
    pub async fn background_output(
        &self,
        task_id: &str,
        offset: u64,
    ) -> Result<BackgroundOutputResult, ClientError> {
        self.call(
            methods::BACKGROUND_OUTPUT,
            &BackgroundOutputParams {
                id: task_id.to_owned(),
                offset,
            },
        )
        .await
    }

    /// 终止后台任务。
    pub async fn kill_background(
        &self,
        task_id: &str,
    ) -> Result<BackgroundKillResult, ClientError> {
        self.call(
            methods::BACKGROUND_KILL,
            &BackgroundKillParams {
                id: task_id.to_owned(),
            },
        )
        .await
    }
}
