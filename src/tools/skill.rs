use std::sync::Arc;

use rig::tool::Tool;
use schemars::JsonSchema;
use serde::Deserialize;

use crate::{AgentError, json_schema_for, skills::SkillRegistry};

#[derive(Clone)]
pub struct LoadSkillTool {
    skills: Arc<SkillRegistry>,
}

impl LoadSkillTool {
    pub fn new(skills: Arc<SkillRegistry>) -> Self {
        Self { skills }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LoadSkillArgs {
    /// Skill name to load.
    name: String,
}

impl Tool for LoadSkillTool {
    const NAME: &'static str = "load_skill";
    type Error = AgentError;
    type Args = LoadSkillArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> rig::completion::ToolDefinition {
        rig::completion::ToolDefinition {
            name: Self::NAME.to_string(),
            description: "Load a skill by name to get its full instructions on demand.".to_string(),
            parameters: json_schema_for::<LoadSkillArgs>(),
        }
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let Some(skill) = self.skills.get(&args.name) else {
            let available = self
                .skills
                .all()
                .into_iter()
                .map(|skill| skill.frontmatter.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");

            return Err(AgentError::Message(format!(
                "unknown skill '{}'. available skills: {}",
                args.name, available
            )));
        };

        Ok(format!(
            "<skill name=\"{}\">\n{}\n</skill>",
            skill.frontmatter.name, skill.instructions
        ))
    }
}
