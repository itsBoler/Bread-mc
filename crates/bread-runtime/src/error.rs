use bread_resources::ResourceError;
use bread_simulation::SimulationError;

#[derive(Debug, thiserror::Error)]
pub enum RuntimeError {
    /// CLI/configuration could not be interpreted.
    #[error("invalid arguments: {0}")]
    Args(String),

    /// Resource layer failure (pack open/parse).
    #[error(transparent)]
    Resources(#[from] ResourceError),

    /// Scheduler failure (e.g. rejected tick rate).
    #[error(transparent)]
    Simulation(#[from] SimulationError),

    /// World storage failure.
    #[error(transparent)]
    World(#[from] bread_world::WorldError),

    /// Player/inventory persistence failure.
    #[error(transparent)]
    PlayerState(#[from] crate::player_state::PlayerStateError),

    /// Simulation snapshot container/runtime failure.
    #[error(transparent)]
    SimulationState(#[from] crate::simulation_state::SimulationStateError),

    /// Renderer/scene setup failure (e.g. invalid lighting).
    #[error(transparent)]
    Render(#[from] bread_render::RenderError),
}
