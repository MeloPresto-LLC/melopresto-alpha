// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use crate::{MidiError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryPhase {
    Disconnected,
    Discovering,
    EnablingProfile,
    RequestingDefinition,
    RequestingState,
    Ready,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryCommand {
    AllSoundOff,
    ResetAllControllers,
    SendDiscovery,
    EnableMeloProfile,
    RequestDefinition,
    RequestCompleteState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecoveryCommands {
    commands: [RecoveryCommand; 4],
    len: usize,
}

impl RecoveryCommands {
    fn one(command: RecoveryCommand) -> Self {
        Self {
            commands: [command; 4],
            len: 1,
        }
    }

    fn reset_pair() -> Self {
        Self {
            commands: [
                RecoveryCommand::AllSoundOff,
                RecoveryCommand::ResetAllControllers,
                RecoveryCommand::AllSoundOff,
                RecoveryCommand::AllSoundOff,
            ],
            len: 2,
        }
    }

    pub fn as_slice(&self) -> &[RecoveryCommand] {
        &self.commands[..self.len]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecoveryMachine {
    phase: RecoveryPhase,
    retries: u8,
    maximum_retries: u8,
}

impl RecoveryMachine {
    pub const fn new(maximum_retries: u8) -> Result<Self> {
        if maximum_retries == 0 {
            return Err(MidiError::InvalidMessage);
        }
        Ok(Self {
            phase: RecoveryPhase::Disconnected,
            retries: 0,
            maximum_retries,
        })
    }

    pub const fn phase(self) -> RecoveryPhase {
        self.phase
    }

    pub fn disconnected(&mut self) -> RecoveryCommands {
        self.phase = RecoveryPhase::Disconnected;
        self.retries = 0;
        RecoveryCommands::reset_pair()
    }

    pub fn connected(&mut self) -> RecoveryCommands {
        self.phase = RecoveryPhase::Discovering;
        self.retries = 0;
        RecoveryCommands::one(RecoveryCommand::SendDiscovery)
    }

    pub fn discovery_confirmed(&mut self) -> Result<RecoveryCommands> {
        self.require(RecoveryPhase::Discovering)?;
        self.phase = RecoveryPhase::EnablingProfile;
        self.retries = 0;
        Ok(RecoveryCommands::one(RecoveryCommand::EnableMeloProfile))
    }

    pub fn profile_enabled(&mut self) -> Result<RecoveryCommands> {
        self.require(RecoveryPhase::EnablingProfile)?;
        self.phase = RecoveryPhase::RequestingDefinition;
        self.retries = 0;
        Ok(RecoveryCommands::one(RecoveryCommand::RequestDefinition))
    }

    pub fn definition_received(&mut self) -> Result<RecoveryCommands> {
        self.require(RecoveryPhase::RequestingDefinition)?;
        self.phase = RecoveryPhase::RequestingState;
        self.retries = 0;
        Ok(RecoveryCommands::one(RecoveryCommand::RequestCompleteState))
    }

    pub fn state_received(&mut self) -> Result<()> {
        self.require(RecoveryPhase::RequestingState)?;
        self.phase = RecoveryPhase::Ready;
        self.retries = 0;
        Ok(())
    }

    pub fn timeout(&mut self) -> Result<RecoveryCommands> {
        let command = match self.phase {
            RecoveryPhase::Discovering => RecoveryCommand::SendDiscovery,
            RecoveryPhase::EnablingProfile => RecoveryCommand::EnableMeloProfile,
            RecoveryPhase::RequestingDefinition => RecoveryCommand::RequestDefinition,
            RecoveryPhase::RequestingState => RecoveryCommand::RequestCompleteState,
            _ => return Err(MidiError::InvalidMessage),
        };
        if self.retries >= self.maximum_retries {
            self.phase = RecoveryPhase::Unavailable;
            return Err(MidiError::Timeout);
        }
        self.retries += 1;
        Ok(RecoveryCommands::one(command))
    }

    fn require(&self, phase: RecoveryPhase) -> Result<()> {
        if self.phase == phase {
            Ok(())
        } else {
            Err(MidiError::InvalidMessage)
        }
    }
}
