//! The connection underneath Signal's protocol, with a limit on what is read ahead of delivery.
//!
//! Signal's library accepts a single message of 64 MiB and offers no setting for that. Pausing the
//! reading here keeps what it buffers inside the pending-message limit.

use std::fmt;
use std::io::{self, IoSlice};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Waker, ready};

use libsignal_net::connect_state::DefaultConnectorFactory;
use libsignal_net::infra::route::{Connector, ConnectorFactory};
use libsignal_net::infra::{Connection, TransportInfo};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

#[derive(Debug, Default)]
struct Usage {
    bytes: usize,
    paused: Option<Waker>,
}

/// How many bytes may be read before a message has to arrive.
#[derive(Debug)]
pub struct ReadBudget {
    limit: usize,
    usage: Mutex<Usage>,
}

impl ReadBudget {
    #[must_use]
    pub fn new(limit: usize) -> Arc<Self> {
        Arc::new(Self {
            limit,
            usage: Mutex::default(),
        })
    }

    /// Something whole has arrived, so reading may go on.
    pub fn delivered(&self) {
        let paused = {
            let mut usage = self.usage.lock().unwrap_or_else(PoisonError::into_inner);
            usage.bytes = 0;
            usage.paused.take()
        };
        if let Some(paused) = paused {
            paused.wake();
        }
    }

    fn poll_room(&self, context: &Context<'_>) -> Poll<usize> {
        let mut usage = self.usage.lock().unwrap_or_else(PoisonError::into_inner);
        let room = self.limit.saturating_sub(usage.bytes);
        if room == 0 {
            usage.paused = Some(context.waker().clone());
            Poll::Pending
        } else {
            Poll::Ready(room)
        }
    }

    fn spend(&self, bytes: usize) {
        let mut usage = self.usage.lock().unwrap_or_else(PoisonError::into_inner);
        usage.bytes = usage.bytes.saturating_add(bytes);
    }
}

pub struct Metered<Stream> {
    stream: Stream,
    budget: Arc<ReadBudget>,
}

impl<Stream> Metered<Stream> {
    #[must_use]
    pub const fn new(stream: Stream, budget: Arc<ReadBudget>) -> Self {
        Self { stream, budget }
    }
}

impl<Stream> fmt::Debug for Metered<Stream> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Metered").finish_non_exhaustive()
    }
}

impl<Stream: AsyncRead + Unpin> AsyncRead for Metered<Stream> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if buffer.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        let room = ready!(self.budget.poll_room(context));
        let wanted = buffer.remaining().min(room);
        let mut limited = ReadBuf::new(buffer.initialize_unfilled_to(wanted));
        ready!(Pin::new(&mut self.stream).poll_read(context, &mut limited))?;
        let read = limited.filled().len();
        self.budget.spend(read);
        buffer.advance(read);
        Poll::Ready(Ok(()))
    }
}

impl<Stream: AsyncWrite + Unpin> AsyncWrite for Metered<Stream> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(context, bytes)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        slices: &[IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write_vectored(context, slices)
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(context)
    }
}

impl<Stream: Connection> Connection for Metered<Stream> {
    fn transport_info(&self) -> TransportInfo {
        self.stream.transport_info()
    }
}

/// Signal's own connectors, each with its connection metered.
#[derive(Debug, Clone)]
pub struct MeteredConnectorFactory {
    budget: Arc<ReadBudget>,
}

impl MeteredConnectorFactory {
    #[must_use]
    pub const fn new(budget: Arc<ReadBudget>) -> Self {
        Self { budget }
    }
}

impl<Route> ConnectorFactory<Route> for MeteredConnectorFactory
where
    DefaultConnectorFactory: ConnectorFactory<Route>,
    <DefaultConnectorFactory as ConnectorFactory<Route>>::Connector: Sync,
    Route: Send,
{
    type Connector =
        MeteredConnector<<DefaultConnectorFactory as ConnectorFactory<Route>>::Connector>;
    type Connection = Metered<<DefaultConnectorFactory as ConnectorFactory<Route>>::Connection>;

    fn make(&self) -> Self::Connector {
        MeteredConnector {
            connector: DefaultConnectorFactory.make(),
            budget: Arc::clone(&self.budget),
        }
    }
}

pub struct MeteredConnector<Inner> {
    connector: Inner,
    budget: Arc<ReadBudget>,
}

impl<Inner> fmt::Debug for MeteredConnector<Inner> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MeteredConnector")
            .finish_non_exhaustive()
    }
}

impl<Route, Inner> Connector<Route, ()> for MeteredConnector<Inner>
where
    Inner: Connector<Route, ()> + Sync,
    Route: Send,
{
    type Connection = Metered<Inner::Connection>;
    type Error = Inner::Error;

    fn connect_over(
        &self,
        (): (),
        route: Route,
        log_tag: &str,
    ) -> impl Future<Output = Result<Self::Connection, Self::Error>> + Send {
        let connecting = self.connector.connect_over((), route, log_tag);
        let budget = Arc::clone(&self.budget);
        async move { Ok(Metered::new(connecting.await?, budget)) }
    }
}
