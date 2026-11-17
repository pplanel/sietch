use sietch_storage::StorageBackend;

pub struct NATSConnection;
pub struct NATSClient{
    url: Url,

};

impl StorageBackend for NATSClient {
    type Connection = NATSConnection;

    fn connect(
        &self,
    ) -> impl Future<Output = Result<Self::Connection, sietch_storage::StorageError>> + Send {

    }

    fn disconnect(
        &self,
        connection: Self::Connection,
    ) -> impl Future<Output = Result<(), sietch_storage::StorageError>> + Send {
        todo!()
    }
}
