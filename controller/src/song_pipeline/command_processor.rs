use super::{Controller, SongPipelineError};
use async_trait::async_trait;
use std::iter::Iterator;

#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub(crate) trait CommandProcessor: Send {
    async fn process(&mut self, command: &str) -> Result<String, String>;
}

pub(crate) struct ControllerCommandProcessor<C: Controller> {
    controller: C
}

fn get_next_part<'a>(parts: &mut impl Iterator<Item=&'a str>) -> Result<&'a str, SongPipelineError> {
    parts.next().ok_or(SongPipelineError::IllFormedCommand)
}

#[async_trait]
impl<C> CommandProcessor for ControllerCommandProcessor<C>
where
    C: Controller,
{
    async fn process(&mut self, command: &str) -> Result<String, String> {
        match Self::dispatch(&mut self.controller, command).await {
            Ok(reply) => Ok(reply.to_string()),
            Err(err) => Err(serde_json::json!({ "error": err.to_string() }).to_string()),
        }
    }
}

impl<C> ControllerCommandProcessor<C>
where
    C: Controller,
{
    pub(crate) fn new(controller: C) -> Self {
        Self { controller }
    }

    async fn dispatch(
        controller: &mut C,
        command: &str,
    ) -> Result<serde_json::Value, SongPipelineError> {
        let mut parts = command.split_whitespace();
        let cmd = parts.next();
        cmd.as_ref().inspect(|c| log::info!("{}", c));
        match cmd {
            Some("connect") => {
                let hostname = get_next_part(&mut parts)?;
                controller.connect(hostname).await?;
                Ok(Self::ack())
            }
            Some("disconnect") => {
                controller.disconnect()?;
                Ok(Self::ack())
            }
            Some("authorize") => {
                let auth_code = get_next_part(&mut parts)?;
                let code_verifier = get_next_part(&mut parts)?;
                controller.authorize(auth_code, code_verifier).await?;
                Ok(Self::ack())
            }
            Some("status") => {
                let username = controller.display_name().await?;
                Ok(serde_json::json!({ "username": username }))
            }
            _ => Err(SongPipelineError::UnknownCommand),
        }
    }

    fn ack() -> serde_json::Value {
        serde_json::json!({ "ack": "ok" })
    }
}

#[cfg(test)]
mod command_processor_tests;
