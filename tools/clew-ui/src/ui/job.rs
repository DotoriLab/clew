//! 변경 1건 또는 읽기 전용 원격 점검의 백그라운드 실행.

use super::actions_exec::ExecutionOutput;
use crate::toggler::Result;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

pub(super) enum JobOutcome {
    Mutation {
        label: String,
        is_review: bool,
        result: Result<ExecutionOutput>,
    },
    ReadOnly {
        label: String,
        result: Result<String>,
    },
}

pub(super) struct Job {
    receiver: Receiver<JobOutcome>,
}

impl Job {
    pub fn spawn_mutation(
        label: impl Into<String>,
        is_review: bool,
        work: impl FnOnce() -> Result<ExecutionOutput> + Send + 'static,
    ) -> Self {
        let (sender, receiver) = channel();
        let label = label.into();
        std::thread::spawn(move || {
            let result = work();
            let _ = sender.send(JobOutcome::Mutation {
                label,
                is_review,
                result,
            });
        });
        Self { receiver }
    }

    pub fn spawn_readonly(
        label: impl Into<String>,
        work: impl FnOnce() -> Result<String> + Send + 'static,
    ) -> Self {
        let (sender, receiver) = channel();
        let label = label.into();
        std::thread::spawn(move || {
            let result = work();
            let _ = sender.send(JobOutcome::ReadOnly { label, result });
        });
        Self { receiver }
    }

    /// 아직 실행 중이면 `None`. 기다리지 않는다.
    pub fn poll(&self) -> Option<JobOutcome> {
        match self.receiver.try_recv() {
            Ok(outcome) => Some(outcome),
            Err(TryRecvError::Empty) => None,
            // 스레드가 패닉해도 화면이 "적용 중"에 갇히지 않는다.
            Err(TryRecvError::Disconnected) => Some(JobOutcome::ReadOnly {
                label: "작업".into(),
                result: Err("작업 스레드가 중단됐다".into()),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(job: &Job) -> JobOutcome {
        loop {
            if let Some(outcome) = job.poll() {
                return outcome;
            }
            std::thread::yield_now();
        }
    }

    #[test]
    fn poll_does_not_block_while_work_runs() {
        let (release, blocked) = channel::<()>();
        let job = Job::spawn_mutation("시험", false, move || {
            blocked.recv().map_err(|e| e.to_string())?;
            Ok(ExecutionOutput::Banner("완료".into()))
        });
        assert!(job.poll().is_none());
        release.send(()).unwrap();
        assert!(matches!(
            wait(&job),
            JobOutcome::Mutation { result: Ok(_), .. }
        ));
    }

    #[test]
    fn a_panicking_worker_becomes_an_error() {
        let job = Job::spawn_mutation("패닉", false, || panic!("시험용 패닉"));
        assert!(matches!(
            wait(&job),
            JobOutcome::ReadOnly { result: Err(_), .. }
        ));
    }
}
