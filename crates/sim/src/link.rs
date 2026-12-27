//! The world's side of its connections to the stand-in processes.

use crate::stage::Stage;
use futures::channel::mpsc;
use nix::cmsg_space;
use nix::sys::socket::{
    AddressFamily, Backlog, ControlMessage, ControlMessageOwned, MsgFlags, SockFlag, SockType,
    UnixAddr, accept4, bind, listen, recvmsg, sendmsg, socket,
};
use serde_json::Value;
use std::io::{IoSlice, IoSliceMut};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::rc::Rc;

const PACKET: usize = 256 * 1024;

pub struct Packet {
    pub body: Value,
    pub fds: Vec<OwnedFd>,
}

/// One stand-in process. It ends when this is dropped.
#[derive(Clone)]
pub struct Link(Rc<OwnedFd>);

impl Link {
    pub fn tell(&self, order: &Value, fds: &[RawFd]) {
        let text = order.to_string();
        let rights = [ControlMessage::ScmRights(fds)];
        let rights = if fds.is_empty() { &[][..] } else { &rights[..] };
        // A process that is gone hears nothing.
        let _ = sendmsg::<()>(
            self.0.as_raw_fd(),
            &[IoSlice::new(text.as_bytes())],
            rights,
            MsgFlags::MSG_NOSIGNAL,
            None,
        );
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // The world still reads from its own copy of the socket; this is what the process sees as the end.
        if Rc::strong_count(&self.0) == 1 {
            unsafe { libc::shutdown(self.0.as_raw_fd(), libc::SHUT_RDWR) };
        }
    }
}

/// `None` when the process is gone.
fn receive(fd: RawFd) -> Option<Packet> {
    let mut buffer = vec![0; PACKET];
    let mut space = cmsg_space!([RawFd; 4]);
    let mut parts = [IoSliceMut::new(&mut buffer)];
    let message =
        recvmsg::<()>(fd, &mut parts, Some(&mut space), MsgFlags::MSG_CMSG_CLOEXEC).ok()?;
    let mut fds = Vec::new();
    for control in message.cmsgs() {
        if let ControlMessageOwned::ScmRights(received) = control {
            fds.extend(
                received
                    .into_iter()
                    .map(|fd| unsafe { OwnedFd::from_raw_fd(fd) }),
            );
        }
    }
    let length = message.bytes;
    (length > 0).then(|| Packet {
        body: serde_json::from_slice(&buffer[..length]).expect("a stand-in speaks JSON"),
        fds,
    })
}

/// Every stand-in that joins the world, with what it says from then on.
pub fn joins(
    stage: &Rc<Stage>,
) -> mpsc::UnboundedReceiver<(Link, mpsc::UnboundedReceiver<Packet>)> {
    let path = stage.world.borrow().logs().with_file_name("world.sock");
    let door = socket(
        AddressFamily::Unix,
        SockType::SeqPacket,
        SockFlag::SOCK_CLOEXEC,
        None,
    )
    .expect("a socket");
    bind(
        door.as_raw_fd(),
        &UnixAddr::new(&path).expect("a short path"),
    )
    .expect("the world's own socket");
    listen(&door, Backlog::new(64).expect("a small number")).expect("listen");
    let (tell, joined) = mpsc::unbounded();
    let watcher = Rc::clone(stage);
    stage.watch(door.as_raw_fd(), move || {
        let fd = accept4(door.as_raw_fd(), SockFlag::SOCK_CLOEXEC).expect("a stand-in joins");
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let copy = fd.try_clone().expect("a copy of a socket");
        let (say, said) = mpsc::unbounded();
        watcher.watch(copy.as_raw_fd(), move || {
            receive(copy.as_raw_fd()).is_some_and(|packet| say.unbounded_send(packet).is_ok())
        });
        tell.unbounded_send((Link(Rc::new(fd)), said)).is_ok()
    });
    joined
}
