use miden_client::auth::AuthFalcon512Rpo;
use rand::RngCore;
use std::sync::Arc;
use tokio::time::Duration;
use miden_client::{
    account::{
        component::{BasicFungibleFaucet, BasicWallet},
        AccountBuilder, AccountStorageMode, AccountType,
    },
    asset::{FungibleAsset, TokenSymbol},
    auth::AuthSecretKey,
    builder::ClientBuilder,
    keystore::FilesystemKeyStore,
    rpc::{Endpoint, GrpcClient},
    transaction::TransactionRequestBuilder,
    ClientError, Felt,
};
use miden_client_sqlite_store::ClientBuilderSqliteExt;

#[tokio::main]
async fn main() -> Result<(), ClientError> {
    // --- 1. INITIALIZE CLIENT ---
    let endpoint = Endpoint::new(
        "https".to_string(), 
        "rpc.testnet.miden.io".to_string(), 
        Some(443)
    );
    
    let rpc_client = Arc::new(GrpcClient::new(&endpoint, 10_000));
    let keystore_path = std::path::PathBuf::from("./keystore");
    let keystore = Arc::new(FilesystemKeyStore::new(keystore_path).unwrap());
    let store_path = std::path::PathBuf::from("./store.sqlite3");

    let mut client = ClientBuilder::new()
        .rpc(rpc_client)
        .sqlite_store(store_path)
        .authenticator(keystore.clone())
        .build()
        .await?;

    println!("Client started! Syncing with Testnet...");
    client.sync_state().await?;
    println!("Successfully synced!");

    // --- 2. CREATE ALICE ---
    println!("\n[Step 1] Creating Alice's account...");
    let mut alice_seed = [0u8; 32];
    client.rng().fill_bytes(&mut alice_seed);
    let alice_key = AuthSecretKey::new_falcon512_rpo();

    let alice_account = AccountBuilder::new(alice_seed)
        .account_type(AccountType::RegularAccountUpdatableCode)
        .storage_mode(AccountStorageMode::Public)
        .with_auth_component(AuthFalcon512Rpo::new(alice_key.public_key().to_commitment()))
        .with_component(BasicWallet)
        .build()
        .unwrap();

    client.add_account(&alice_account, false).await?;
    keystore.add_key(&alice_key).unwrap();
    println!("Alice created! ID: {}", alice_account.id().to_bech32(miden_client::address::NetworkId::Testnet));

    // --- 3. DEPLOY FAUCET ---
    println!("\n[Step 2] Deploying MID Token Faucet...");
    let mut faucet_seed = [0u8; 32];
    client.rng().fill_bytes(&mut faucet_seed);
    let faucet_key = AuthSecretKey::new_falcon512_rpo();

    let faucet_account = AccountBuilder::new(faucet_seed)
        .account_type(AccountType::FungibleFaucet)
        .storage_mode(AccountStorageMode::Public)
        .with_auth_component(AuthFalcon512Rpo::new(faucet_key.public_key().to_commitment()))
        .with_component(BasicFungibleFaucet::new(
            TokenSymbol::new("MID").unwrap(), 
            8, 
            Felt::new(1_000_000)
        ).unwrap())
        .build()
        .unwrap();

    client.add_account(&faucet_account, false).await?;
    keystore.add_key(&faucet_key).unwrap();
    println!("Faucet deployed! ID: {}", faucet_account.id().to_bech32(miden_client::address::NetworkId::Testnet));

    // --- 4. MINT TOKENS ---
    println!("\n[Step 3] Minting 100 MID tokens for Alice...");
    let asset = FungibleAsset::new(faucet_account.id(), 100).unwrap();
    let mint_request = TransactionRequestBuilder::new()
        .build_mint_fungible_asset(
            asset, 
            alice_account.id(), 
            miden_client::note::NoteType::Public, 
            client.rng()
        ).unwrap();

    client.submit_new_transaction(faucet_account.id(), mint_request).await?;
    println!("Mint transaction submitted!");

    // --- 5. CONSUME TOKENS ---
    println!("Waiting for Testnet to process Alice's note...");
    loop {
        client.sync_state().await?;
        let notes = client.get_consumable_notes(Some(alice_account.id())).await?;
        
        if !notes.is_empty() {
            println!("Found {} notes! Consuming now...", notes.len());
            let consume_notes = notes.iter().map(|(n, _)| n.clone().try_into().unwrap()).collect();
            let consume_req = TransactionRequestBuilder::new().build_consume_notes(consume_notes).unwrap();
            client.submit_new_transaction(alice_account.id(), consume_req).await?;
            println!("Tokens successfully added to Alice's balance!");
            break;
        }
        tokio::time::sleep(Duration::from_secs(10)).await;
        println!("Still waiting for notes...");
    }

    // --- 6. DEPLOY COUNTER CONTRACT ---
    println!("\n[Step 4] Compiling and Deploying Counter Contract...");
    
    let counter_code = std::fs::read_to_string("masm/accounts/counter.masm")
        .expect("Make sure masm/accounts/counter.masm exists!");

    let counter_slot_name = miden_client::account::StorageSlotName::new("miden::tutorials::counter").unwrap();

    let component_code = miden_client::assembly::CodeBuilder::new()
        .compile_component_code("external_contract::counter_contract", &counter_code)
        .unwrap();

    let counter_component = miden_client::account::AccountComponent::new(
        component_code,
        vec![miden_client::account::StorageSlot::with_value(counter_slot_name.clone(), [Felt::new(0); 4].into())],
    ).unwrap().with_supports_all_types();

    let mut counter_seed = [0_u8; 32];
    client.rng().fill_bytes(&mut counter_seed);

    let counter_contract = AccountBuilder::new(counter_seed)
        .account_type(AccountType::RegularAccountImmutableCode)
        .storage_mode(AccountStorageMode::Public)
        .with_component(counter_component)
        .with_auth_component(miden_client::auth::NoAuth)
        .build()
        .unwrap();

    client.add_account(&counter_contract, false).await.unwrap();

    println!("Success! Counter Contract Deployed.");
    println!("Contract ID: {}", counter_contract.id().to_bech32(miden_client::address::NetworkId::Testnet));

    Ok(())
}