#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Button {
    Play,
    Shuffle,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Command {
    Pause,
    Resume,
    SetShuffle { enabled: bool, resume: bool },
    Start,
    StartShuffled,
}

pub(super) fn command(
    button: Button,
    same_queue: bool,
    contains_current: bool,
    playing: bool,
    shuffled: bool,
) -> Command {
    use Command::*;
    match button {
        Button::Play if playing && contains_current => Pause,
        Button::Play if !playing && same_queue && contains_current => Resume,
        Button::Play => Start,
        Button::Shuffle if !same_queue => StartShuffled,
        Button::Shuffle => SetShuffle {
            enabled: !shuffled,
            resume: !playing,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{command, Button::*, Command::*};

    #[test]
    fn shared_song_pauses_but_only_resumes_from_its_own_queue() {
        for same in [false, true] {
            assert_eq!(command(Play, same, true, true, false), Pause);
            assert_eq!(
                command(Play, same, true, false, false),
                if same { Resume } else { Start }
            );
            assert_eq!(command(Play, same, false, true, false), Start);
            assert_eq!(command(Play, same, false, false, false), Start);
        }
    }

    #[test]
    fn shuffle_toggles_only_in_the_current_queue() {
        for shuffled in [false, true] {
            for playing in [false, true] {
                for contains in [false, true] {
                    assert_eq!(
                        command(Shuffle, true, contains, playing, shuffled),
                        SetShuffle {
                            enabled: !shuffled,
                            resume: !playing
                        }
                    );
                    assert_eq!(
                        command(Shuffle, false, contains, playing, shuffled),
                        StartShuffled
                    );
                }
            }
        }
    }
}
