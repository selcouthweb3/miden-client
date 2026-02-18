use std::sync::Arc;
use miden_client::{
    builder::ClientBuilder,
    rpc::{Endpoint, GrpcClient},
    keystore::FilesystemKeyStore,
    ClientError,
};
use miden_client_sqlite_store::ClientBuilderSqliteExt;

#[tokio::main]
async fn main() -> Result<(), ClientError> {
    // 1. Tell the client to connect to the Testnet
    let endpoint = Endpoint::testnet();
    let timeout_ms = 10_000;
    let rpc_client = Arc::new(GrpcClient::new(&endpoint, timeout_ms));

    // 2. Setup the Keystore (where your private keys live)
    let keystore_path = std::path::PathBuf::from("./keystore");
    let keystore = Arc::new(FilesystemKeyStore::new(keystore_path).unwrap());

    // 3. Setup the Store (a local database file to track your assets)
    let store_path = std::path::PathBuf::from("./store.sqlite3");

    // 4. Build the Client
    let mut client = ClientBuilder::new()
        .rpc(rpc_client)
        .sqlite_store(store_path)
        .authenticator(keystore.clone())
        .build()
        .await?;

    println!("Client initialized successfully!");

    // 5. Sync with the network to see the latest block
    let sync_summary = client.sync_state().await?;
    println!("Successfully synced! Latest block on Miden: {}", sync_summary.block_num);

    Ok(())
}