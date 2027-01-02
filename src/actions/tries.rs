//! Going on when a model doesn't answer: asking again after a while, sending less, asking the model that
//! someone picked as their backup, or doing without a summary.
//!
//! Nothing a nano did gets lost or happens twice by that. Each finished step is saved, so only the answer that
//! never came is asked for again.

use std::sync::Arc;
use std::time::Duration;

use crate::actions::runs::SoFar;
use crate::ai::page_pictures::PagePictures;
use crate::ai::room::TooLong;
use crate::ai::{ChosenModel, Remedy, RunFailure};
use crate::config::services::WorkConfig;
use crate::models::{Nano, Run};

/// How often each model is asked again before that ends the run, and how much longer each pause is than the
/// first one.
const PAUSES: [u32; 3] = [1, 4, 10];

/// The longest pause a provider may ask for. Someone may be waiting for an answer.
const LONGEST: Duration = Duration::from_mins(1);

/// How often a request may turn out too long until it's short enough.
const MAX_SHORTER: usize = 4;

/// The model a run works with now, and what goes by that.
pub struct With {
    pub model: Arc<ChosenModel>,
    /// Whether it can look at the nano's screens.
    pub can_see: bool,
    pub pictures: PagePictures,
}

impl With {
    pub async fn new(model: Arc<ChosenModel>, has_screen: bool) -> laravel::Result<Self> {
        Ok(Self {
            can_see: has_screen && model.can_see().await?,
            pictures: PagePictures::for_model(Arc::clone(&model)),
            model,
        })
    }
}

/// What a run does after its model didn't answer.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    /// Ask the same one, after this long.
    Again(Duration),
    Backup,
    GiveUp,
}

/// How often a run has tried without getting any further.
#[derive(Default)]
pub struct Tries {
    /// How many steps were done when it last failed.
    finished: usize,
    again: usize,
    shorter: usize,
    is_on_backup: bool,
    pub too_long: TooLong,
}

impl Tries {
    /// The model a run begins with: the one for its work, or the backup if that can't even be asked.
    pub async fn first_model(&mut self, nano: &Nano, run: &Run) -> laravel::Result<Arc<ChosenModel>> {
        let error = match ChosenModel::for_run(nano, run).await {
            Ok(model) => return Ok(Arc::new(model)),
            Err(error) => error,
        };

        if RunFailure::remedy(&error) == Remedy::Nothing {
            return Err(error);
        }

        let Some(backup) = ChosenModel::backup_for_run(nano, run).await? else {
            return Err(error);
        };
        laravel::report(error);
        self.is_on_backup = true;

        Ok(Arc::new(backup))
    }

    /// The backup of the run's person, if it's not what didn't answer.
    pub async fn backup(
        &mut self,
        now: &ChosenModel,
        nano: &Nano,
        run: &Run,
    ) -> laravel::Result<Option<Arc<ChosenModel>>> {
        self.is_on_backup = true;
        self.start_over();

        // One that can't be used either doesn't matter, because what went wrong first says more...
        let backup = match ChosenModel::backup_for_run(nano, run).await {
            Ok(backup) => backup,
            Err(error) => {
                laravel::report(error);
                None
            }
        };

        Ok(backup.filter(|backup| !backup.is_same(now)).map(Arc::new))
    }

    /// Whether a request was too long, and it's worth sending less of it.
    pub fn may_shorten(&mut self, error: &laravel::Error, so_far: &SoFar) -> bool {
        self.look(so_far);

        let Some(too_long) = TooLong::read(error).filter(|_| self.shorter < MAX_SHORTER) else {
            return false;
        };

        self.shorter += 1;
        self.too_long = too_long;

        true
    }

    /// Whether the last request was asked for again already, because it failed.
    pub fn has_tried_again(&self) -> bool {
        self.again > 0
    }

    /// What to do after an explained error, whose provider may have asked for a pause.
    pub fn after(&mut self, error: &laravel::Error, asked: Option<Duration>, so_far: &SoFar) -> Next {
        self.look(so_far);

        let remedy = RunFailure::remedy(error);
        let pause = PAUSES.get(self.again).map(|times| first_pause() * *times);
        let pause = pause.map(|pause| pause.max(asked.unwrap_or_default()));

        if remedy == Remedy::TryAgain
            && let Some(pause) = pause.filter(|pause| *pause <= LONGEST)
        {
            self.again += 1;

            return Next::Again(pause);
        }

        if remedy == Remedy::Nothing || self.is_on_backup {
            Next::GiveUp
        } else {
            Next::Backup
        }
    }

    /// A run does without a summary now, so its own work gets all the tries again.
    pub fn start_over(&mut self) {
        (self.again, self.shorter) = (0, 0);
    }

    /// Whatever got further since then starts over.
    fn look(&mut self, so_far: &SoFar) {
        if so_far.finished > self.finished {
            self.finished = so_far.finished;
            self.start_over();
        }
    }
}

/// Whether something beside the run's own work is worth asking for again after an explained error, once it's been
/// tried this often. Waits until then.
pub async fn may_ask_again(error: &laravel::Error, tried: usize) -> bool {
    let Some(times) = PAUSES
        .get(tried)
        .filter(|_| RunFailure::remedy(error) == Remedy::TryAgain)
    else {
        return false;
    };

    tokio::time::sleep(first_pause() * *times).await;

    true
}

fn first_pause() -> Duration {
    Duration::from_secs(laravel::config().section::<WorkConfig>().retry_pause)
}
