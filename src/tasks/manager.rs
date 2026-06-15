use crate::map::loader::Interactable;
use crate::systems::navigation::{CompassState, NavigationCache};
use macroquad::rand;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub object_id: String,
    pub task_type: String,
    pub is_completed: bool,
}

#[derive(Debug)]
pub struct TaskManager {
    pub active_tasks: Vec<Task>,
    pub lists_completed: u32,
    pub selected_task_id: Option<String>,
    pub nav_cache: Option<NavigationCache>,
    pub compass_state: CompassState,
}

impl TaskManager {
    pub fn new() -> Self {
        Self {
            active_tasks: Vec::new(),
            lists_completed: 0,
            selected_task_id: None,
            nav_cache: None,
            compass_state: CompassState::default(),
        }
    }

    pub fn update_navigation(&mut self, _player_x: f32, _player_y: f32) {}

    pub fn generate_new_list(&mut self, interactables: &[Interactable], count: usize) {
        self.active_tasks.clear();
        self.selected_task_id = None;

        let mut available: Vec<&Interactable> =
            interactables.iter().filter(|i| i.active).collect();

        let mut selected = Vec::new();

        while selected.len() < count && !available.is_empty() {
            let idx = rand::gen_range(0, available.len());
            let item = available.remove(idx);

            selected.push(Task {
                object_id: item.id.clone(),
                task_type: item.int_type.clone(),
                is_completed: false,
            });
        }

        self.active_tasks = selected;
    }

    pub fn replace_task_list(&mut self, tasks: Vec<Task>, lists_completed: u32) {
        self.active_tasks = tasks;
        self.lists_completed = lists_completed;

        if let Some(selected) = &self.selected_task_id {
            let still_active = self.is_task_active(selected);
            if !still_active {
                self.selected_task_id = None;
                self.nav_cache = None;
            }
        }
    }

    pub fn is_task_active(&self, object_id: &str) -> bool {
        self.active_tasks
            .iter()
            .any(|t| t.object_id == object_id && !t.is_completed)
    }

    pub fn has_task(&self, object_id: &str) -> bool {
        self.active_tasks
            .iter()
            .any(|t| t.object_id == object_id)
    }

    pub fn get_task_type(&self, object_id: &str) -> Option<String> {
        self.active_tasks
            .iter()
            .find(|t| t.object_id == object_id)
            .map(|t| t.task_type.clone())
    }

    pub fn task_type_matches(&self, object_id: &str, task_type: &str) -> bool {
        self.get_task_type(object_id)
            .map(|existing| existing == task_type)
            .unwrap_or(false)
    }

    pub fn complete_task(&mut self, object_id: &str) -> bool {
        for task in &mut self.active_tasks {
            if task.object_id == object_id {
                task.is_completed = true;
            }
        }

        if let Some(selected) = &self.selected_task_id {
            if selected == object_id {
                self.selected_task_id = None;
                self.nav_cache = None;
            }
        }

        let all_done = !self.active_tasks.is_empty()
            && self.active_tasks.iter().all(|t| t.is_completed);

        if all_done {
            self.lists_completed += 1;
        }

        all_done
    }
}