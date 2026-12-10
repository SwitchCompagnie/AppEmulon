use super::netobj;
use crate::net::http::{Answer, Auth, Scheme};
use crate::objc::{self, alloc_object, msg, ClassTemplate, Id, Sel, NIL};
use crate::Machine;

const METHOD_TRUST: &str = "NSURLAuthenticationMethodServerTrust";
const PERSISTENCE_NONE: u32 = 0;

#[derive(serde::Serialize, serde::Deserialize)]
struct Sender {
    conn: Id,
    challenge: Id,
    trust: bool,
    answered: bool,
}

pub fn wants_trust_challenges(m: &mut Machine, delegate: Id) -> bool {
    delegate != NIL
        && (objc::responds_to(m, delegate, "connection:willSendRequestForAuthenticationChallenge:")
            || (objc::responds_to(m, delegate, "connection:canAuthenticateAgainstProtectionSpace:") && objc::responds_to(m, delegate, "connection:didReceiveAuthenticationChallenge:")))
}

fn shared_storage(m: &mut Machine) -> Id {
    objc::msg_class(m, "NSURLCredentialStorage", "sharedCredentialStorage", &[])
}

fn uses_storage(m: &mut Machine, conn: Id) -> bool {
    let delegate = m.objc.host::<super::url::ConnectionData>(conn).map(|d| d.delegate).unwrap_or(NIL);
    if delegate != NIL && objc::responds_to(m, delegate, "connectionShouldUseCredentialStorage:") {
        return msg(m, delegate, "connectionShouldUseCredentialStorage:", &[conn]) & 0xff != 0;
    }
    true
}

pub fn present(m: &mut Machine, conn: Id, delegate: Id, auth: Auth) {
    let (space, failures, response, trust) = match auth {
        Auth::Trust { host, port, chain } => {
            let t = crate::frameworks::sectrust::new_peer_trust(m, &chain, Some(host.clone()));
            (netobj::new_space(m, &host, port as i32, "https", None, METHOD_TRUST, t), 0, NIL, true)
        }
        Auth::Http { host, port, protocol, realm, scheme, failures, head } => {
            let method = match scheme {
                Scheme::Basic => "NSURLAuthenticationMethodHTTPBasic",
                Scheme::Digest => "NSURLAuthenticationMethodHTTPDigest",
            };
            let sp = netobj::new_space(m, &host, port as i32, &protocol, realm, method, NIL);
            (sp, failures, crate::net::urlconn::response_object(m, &head), false)
        }
    };
    let proposed = if trust || !uses_storage(m, conn) {
        NIL
    } else {
        let storage = shared_storage(m);
        msg(m, storage, "defaultCredentialForProtectionSpace:", &[space])
    };
    let cls = objc::class_named(m, "NSURLConnectionChallengeSender");
    let sender = alloc_object(m, cls);
    let challenge = netobj::new_challenge(m, space, proposed, failures, response, NIL, sender);
    m.objc.set_host(sender, Sender { conn, challenge, trust, answered: false });
    for o in [space, response, sender] {
        objc::release(m, o);
    }
    if delegate != NIL && objc::responds_to(m, delegate, "connection:willSendRequestForAuthenticationChallenge:") {
        msg(m, delegate, "connection:willSendRequestForAuthenticationChallenge:", &[conn, challenge]);
    } else {
        let can = if delegate != NIL && objc::responds_to(m, delegate, "connection:canAuthenticateAgainstProtectionSpace:") {
            msg(m, delegate, "connection:canAuthenticateAgainstProtectionSpace:", &[conn, space]) & 0xff != 0
        } else {
            !trust
        };
        if can && delegate != NIL && objc::responds_to(m, delegate, "connection:didReceiveAuthenticationChallenge:") {
            msg(m, delegate, "connection:didReceiveAuthenticationChallenge:", &[conn, challenge]);
        } else {
            settle(m, sender, challenge, None);
        }
    }
    objc::release(m, challenge);
}

fn default_answer(m: &mut Machine, conn: Id, challenge: Id, trust: bool) -> Answer {
    if trust {
        return Answer::Plain;
    }
    let Some((_space, proposed, failures)) = netobj::challenge_parts(m, challenge) else { return Answer::Plain };
    if failures > 0 || proposed == NIL || !uses_storage(m, conn) {
        return Answer::Plain;
    }
    match netobj::credential_info(m, proposed) {
        Some(c) if c.trust == NIL && c.identity == NIL => Answer::Credential { user: c.user, password: c.password.unwrap_or_default() },
        _ => Answer::Plain,
    }
}

fn settle(m: &mut Machine, sender: Id, challenge: Id, answer: Option<Answer>) {
    let Some((conn, trust)) = m.objc.host::<Sender>(sender).filter(|s| !s.answered && s.challenge == challenge && challenge != NIL).map(|s| (s.conn, s.trust)) else { return };
    if let Some(s) = m.objc.host_mut::<Sender>(sender) {
        s.answered = true;
    }
    let answer = match answer {
        Some(a) => a,
        None => default_answer(m, conn, challenge, trust),
    };
    if let Some(a) = m.fw.net.conns.iter().find(|a| a.owner == conn) {
        a.job.answer(answer);
    }
}

fn use_credential(m: &mut Machine) {
    let (this, _sel, cred, challenge): (Id, Sel, Id, Id) = m.args();
    let trust = m.objc.host::<Sender>(this).is_some_and(|s| s.trust);
    let answer = match netobj::credential_info(m, cred) {
        None => Answer::Plain,
        Some(c) if c.trust != NIL => {
            if trust {
                Answer::Trust
            } else {
                Answer::Plain
            }
        }
        Some(c) if trust || c.identity != NIL => Answer::Plain,
        Some(c) => {
            let live = m.objc.host::<Sender>(this).is_some_and(|s| !s.answered && s.challenge == challenge);
            if live && c.persistence != PERSISTENCE_NONE {
                if let Some((space, _, _)) = netobj::challenge_parts(m, challenge) {
                    let storage = shared_storage(m);
                    msg(m, storage, "setCredential:forProtectionSpace:", &[cred, space]);
                }
            }
            Answer::Credential { user: c.user, password: c.password.unwrap_or_default() }
        }
    };
    settle(m, this, challenge, Some(answer));
}

fn continue_without(m: &mut Machine) {
    let (this, _sel, challenge): (Id, Sel, Id) = m.args();
    settle(m, this, challenge, Some(Answer::Plain));
}

fn cancel_challenge(m: &mut Machine) {
    let (this, _sel, challenge): (Id, Sel, Id) = m.args();
    settle(m, this, challenge, Some(Answer::Cancel));
}

fn default_handling(m: &mut Machine) {
    let (this, _sel, challenge): (Id, Sel, Id) = m.args();
    settle(m, this, challenge, None);
}

fn reject_space(m: &mut Machine) {
    let (this, _sel, challenge): (Id, Sel, Id) = m.args();
    settle(m, this, challenge, Some(Answer::Plain));
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSURLConnectionChallengeSender",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("useCredential:forAuthenticationChallenge:", use_credential),
        ("continueWithoutCredentialForAuthenticationChallenge:", continue_without),
        ("cancelAuthenticationChallenge:", cancel_challenge),
        ("performDefaultHandlingForAuthenticationChallenge:", default_handling),
        ("rejectProtectionSpaceAndContinueWithChallenge:", reject_space),
    ],
}];
