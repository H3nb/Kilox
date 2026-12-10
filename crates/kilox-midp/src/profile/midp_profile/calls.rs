// SPDX-License-Identifier: GPL-3.0-only
//! Preparation and dispatch for MIDP profile call sites.

#[allow(unused_imports)]
use crate::profile::extensions::*;
pub(crate) mod budget;
pub(crate) mod dispatch;

use crate::profile::midp_media as media;
use crate::profile::midp_net_rms::{http_connection, RmsCall};
use crate::profile::midp_ui::{
    form_binding, CommandCall, CommandConstructor, GameCanvasCall, LcduiCall,
};
use crate::profile::vm::*;

pub(crate) use budget::allocation_need;
pub(crate) use dispatch::invoke_call;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MidpCall {
    CommandInit(CommandConstructor),
    CommandCall(CommandCall),
    HttpCall(http_connection::Call),
    RmsCall(RmsCall),
    Media(media::Call),
    GameCanvasInit,
    GameCanvas(GameCanvasCall),
    Form(form_binding::Call),
    Lcdui(LcduiCall),
    MidletNotify(MidletNotification, ClassId),
    MidletAppProperty(ClassId),
    MidletPlatformRequest(ClassId),
}

impl MidpCall {
    pub(crate) fn resolve(op: Op, environment: &ClassEnvironment) -> Option<Self> {
        let Op::ProfileCall(id) = op else {
            return None;
        };
        environment.profile_call(id)?.operation::<Self>()
    }

    pub(crate) fn op(
        self,
        environment: &mut ClassEnvironment,
        pc: usize,
    ) -> Result<Op, PrepareError> {
        if let Some(id) = environment.find_profile_call(self) {
            return Ok(Op::ProfileCall(id));
        }
        let signature = self.signature(environment, pc)?;
        let id = environment.register_profile_call(ProfileCallSpec::new(signature, self), pc)?;
        Ok(Op::ProfileCall(id))
    }

    fn signature(
        self,
        env: &ClassEnvironment,
        pc: usize,
    ) -> Result<ProfileCallSignature, PrepareError> {
        let mut spec = ProfileCallSignature::default();
        match self {
            Self::CommandInit(_) => {
                spec.owner = Some(env.midp_id(MidpClass::Command));
                spec.method = ProfileMethodConstraint::InitializedConstructor;
            }
            Self::GameCanvasInit => {
                spec.owner = Some(env.midp_id(MidpClass::GameCanvas));
                spec.method = ProfileMethodConstraint::ConstructorLocal;
            }
            Self::CommandCall(call) => {
                spec.receiver = Some(env.midp_id(MidpClass::Command));
                spec.result = Some(call.result());
            }
            Self::HttpCall(call) => {
                spec.receiver = call.receiver_class(env);
                spec.parameters = call.parameters().to_vec();
                spec.result = call.result(env);
            }
            Self::RmsCall(call) => {
                spec.receiver = (!call.is_static()).then(|| env.midp_id(MidpClass::RecordStore));
                spec.parameters = call.parameters_in(env);
                spec.result = call.result(env);
            }
            Self::Media(call) => {
                spec.parameters = call.operands_in(env);
                spec.result = call.result(env);
                spec.method = ProfileMethodConstraint::Owners([
                    env.midp_id(MidpClass::MediaManager),
                    env.midp_id(MidpClass::PcmPlayer),
                ]);
            }
            Self::GameCanvas(call) => {
                let owner = env.midp_id(MidpClass::GameCanvas);
                spec.owner = Some(owner);
                spec.receiver = Some(owner);
                spec.parameters = call
                    .parameters()
                    .iter()
                    .map(|arg| arg.resolve(env))
                    .collect();
                spec.result = call.result(env);
                let (name, descriptor) = call.signature();
                spec.method = ProfileMethodConstraint::Exact {
                    name,
                    descriptor,
                    constructor: false,
                };
            }
            Self::Form(call) => {
                let owner = call.owner(env);
                spec.owner = Some(owner);
                spec.receiver = Some(owner);
                spec.parameters = call
                    .parameters(env)
                    .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
                spec.result = call.result(env);
                let (name, descriptor) = call.signature();
                spec.method = ProfileMethodConstraint::Exact {
                    name,
                    descriptor,
                    constructor: call.is_constructor(),
                };
            }
            Self::Lcdui(call) => {
                spec.receiver = (!call.is_static()).then(|| call.owner(env));
                spec.parameters = call.parameters_in(env);
                spec.result = call.result_in(env);
            }
            Self::MidletNotify(_, owner) => {
                spec.owner = Some(owner);
                spec.receiver = Some(owner);
            }
            Self::MidletAppProperty(owner) | Self::MidletPlatformRequest(owner) => {
                spec.owner = Some(owner);
                spec.receiver = Some(owner);
                spec.parameters = vec![ValueType::Reference(ClassId::String)];
                spec.result = Some(if matches!(self, Self::MidletAppProperty(_)) {
                    ValueType::Reference(ClassId::String)
                } else {
                    ValueType::Int
                });
            }
        }
        spec.affects_timed_events = matches!(self, Self::Media(_));
        spec.affects_presentation = matches!(
            self,
            Self::Lcdui(LcduiCall::Ui(_))
                | Self::Form(_)
                | Self::CommandCall(_)
                | Self::GameCanvas(_)
                | Self::MidletNotify(..)
        );
        Ok(spec)
    }
}
