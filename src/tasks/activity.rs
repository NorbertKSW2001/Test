use crate::tasks::minigame::HoldTask;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityKind {
    TaskListTask,
    RoleAction,
    WorldAction,
}

impl ActivityKind {
    pub fn is_task_list_task(self) -> bool {
        matches!(self, Self::TaskListTask)
    }

    pub fn appears_in_task_list(self) -> bool {
        matches!(self, Self::TaskListTask)
    }

    pub fn uses_task_navigation(self) -> bool {
        matches!(self, Self::TaskListTask)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityCompletionPolicy {
    SubmitTaskListCompletion,
    SubmitRoleActionCompletion,
    SubmitWorldActionCompletion,
    LocalOnly,
}

impl ActivityCompletionPolicy {
    pub fn submits_to_host(self) -> bool {
        !matches!(self, Self::LocalOnly)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityLaunchSpec {
    pub kind: ActivityKind,
    pub object_id: String,
    pub activity_type: String,
}

impl ActivityLaunchSpec {
    pub fn task_list_task(
        object_id: impl Into<String>,
        activity_type: impl Into<String>,
    ) -> Self {
        Self {
            kind: ActivityKind::TaskListTask,
            object_id: object_id.into(),
            activity_type: activity_type.into(),
        }
    }

    pub fn role_action(
        object_id: impl Into<String>,
        activity_type: impl Into<String>,
    ) -> Self {
        Self {
            kind: ActivityKind::RoleAction,
            object_id: object_id.into(),
            activity_type: activity_type.into(),
        }
    }

    pub fn world_action(
        object_id: impl Into<String>,
        activity_type: impl Into<String>,
    ) -> Self {
        Self {
            kind: ActivityKind::WorldAction,
            object_id: object_id.into(),
            activity_type: activity_type.into(),
        }
    }

    pub fn completion_policy(&self) -> ActivityCompletionPolicy {
        match self.kind {
            ActivityKind::TaskListTask => ActivityCompletionPolicy::SubmitTaskListCompletion,
            ActivityKind::RoleAction => ActivityCompletionPolicy::SubmitRoleActionCompletion,
            ActivityKind::WorldAction => ActivityCompletionPolicy::SubmitWorldActionCompletion,
        }
    }
}

#[derive(Debug)]
pub enum ActivityMinigame {
    Hold(HoldTask),
}

impl ActivityMinigame {
    pub fn update(&mut self) {
        match self {
            ActivityMinigame::Hold(task) => task.update(),
        }
    }

    pub fn draw(&self) {
        match self {
            ActivityMinigame::Hold(task) => task.draw(),
        }
    }

    pub fn completed(&self) -> bool {
        match self {
            ActivityMinigame::Hold(task) => task.completed,
        }
    }
}

#[derive(Debug)]
pub struct ActiveActivity {
    pub launch_spec: ActivityLaunchSpec,
    pub completion_policy: ActivityCompletionPolicy,
    pub minigame: ActivityMinigame,
}

impl ActiveActivity {
    pub fn from_launch_spec(launch_spec: ActivityLaunchSpec) -> Self {
        let completion_policy = launch_spec.completion_policy();

        Self {
            minigame: ActivityMinigame::Hold(HoldTask::new(
                &launch_spec.object_id,
                &launch_spec.activity_type,
            )),
            launch_spec,
            completion_policy,
        }
    }

    pub fn task_list_task(
        object_id: impl Into<String>,
        activity_type: impl Into<String>,
    ) -> Self {
        Self::from_launch_spec(ActivityLaunchSpec::task_list_task(
            object_id,
            activity_type,
        ))
    }

    pub fn update(&mut self) {
        self.minigame.update();
    }

    pub fn draw(&self) {
        self.minigame.draw();
    }

    pub fn completed(&self) -> bool {
        self.minigame.completed()
    }

    pub fn kind(&self) -> ActivityKind {
        self.launch_spec.kind
    }

    pub fn object_id(&self) -> &str {
        &self.launch_spec.object_id
    }

    pub fn activity_type(&self) -> &str {
        &self.launch_spec.activity_type
    }

    pub fn should_submit_completion_to_host(&self) -> bool {
        self.completion_policy.submits_to_host()
    }
}