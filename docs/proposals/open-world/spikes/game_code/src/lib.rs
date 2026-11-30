//! Study spike (not engine code): a game's own Rust code as the engine takes it today: one
//! system that runs in the step. It nudges every entity that has a `drift` prop along x.
use rwgpuengine_runtime::Game;
use rwgpuengine_sim::{InputFrame, Systems, World};

/// How far a drifting thing moves in a step. The timing script edits this number.
pub const STEP: f32 = 0.25;

#[derive(Default)]
pub struct Drift;

impl Systems for Drift {
    fn tick(&mut self, world: &mut World, _input: &InputFrame) {
        // Who drifts: a real system would ask an index, not look at everything.
        let ids: Vec<u32> = world.entities.iter().enumerate().filter(|(_, e)| e.enabled && e.props.contains_key("drift")).map(|(i, _)| i as u32).collect();
        for id in ids {
            if let Some(mut e) = world.get_mut(id) {
                e.pos[0] += STEP;
            }
        }
    }
}

impl Game for Drift {
    fn name(&self) -> &str {
        "drift"
    }
}

/// For the web build: proof that the game's code is in the module.
#[unsafe(no_mangle)]
pub extern "C" fn game_step_size_thousandths() -> u32 {
    (STEP * 1000.0) as u32
}
