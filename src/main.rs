use axum::{
    routing::{get},
    http::StatusCode,
    Json, Router,
    extract::{Query, State},
};
use cln_rpc::{self, model::requests::WithdrawRequest, primitives::Sha256};
use cln_rpc::model::requests::FundchannelRequest;
use cln_rpc::primitives::{Amount, AmountOrAll};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::Mutex;

type SharedClient = Arc<Mutex<cln_rpc::ClnRpc>>;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();

    let client = match cln_rpc::ClnRpc::new("/Users/pierre/.lightning/testnet4/lightning-rpc").await {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Failed to connect to cln rpc: {}", e);
            return;
        }
    };

    let shared_client = Arc::new(Mutex::new(client));

    let app = Router::new()
        .route("/channel-request", get(channel_request))
        .route("/open-channel", get(open_channel))
        .route("/withdraw-request", get(withdraw_request))
        .route("/withdraw", get(withdraw))
        .with_state(shared_client);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

//Requests here

async fn channel_request() -> (StatusCode, Json<ChannelRequestResponse>) {
    // generate a random k1 for example purposes
    let crr = ChannelRequestResponse {
        uri: format!("{}@{}", PUB_KEY, IP_ADDRESS),
        callback: "https://example.com/open-channel".to_string(), 
        k1: "dontknow".to_string(),
        tag: REQUESTCHANNELTAG,
    };

    (StatusCode::OK, Json(crr))
}

async fn withdraw_request() -> (StatusCode, Json<WithdrawRequestResponse>) {
    // generate a random k1 for example purposes
    let crr = WithdrawRequestResponse {
        callback: "https://example.com/withdraw".to_string(),
        k1: "dontknow".to_string(),
        tag: WITHDRAWCHANNELTAG,
        defaultDescription: "Withdrawal from service".to_string(),
        minWithdrawable: 1000,  // 1 sat in millisats
        maxWithdrawable: 1000000,  // 1000 sats in millisats
    };

    (StatusCode::OK, Json(crr))
}

//____________________

#[derive(Debug, Deserialize)]
struct OpenChannelParams {
    remoteid: String,
    k1: String,
    #[serde(default)]
    private: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct WithdrawParams {
    k1: String,
    pr: String,  // BOLT11 invoice
}

async fn open_channel(
    State(client): State<SharedClient>,
    Query(params): Query<OpenChannelParams>,
) -> (StatusCode, Json<ChannelOpenResponse>) {
    if params.k1 != "dontknow" {
        return (
            StatusCode::BAD_REQUEST,
            Json(ChannelOpenResponse {
                status: "ERROR".to_string(),
                reason: Some("Invalid k1".to_string()),
                mindepth: None,
                channel_id: None,
                outnum: None,
                tx: None,
                txid: None,
            }),
        );
    }

    let node_id = match params.remoteid.parse() {
        Ok(id) => id,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ChannelOpenResponse {
                    status: "ERROR".to_string(),
                    reason: Some(format!("Invalid node id: {}", e)),
                    mindepth: None,
                    channel_id: None,
                    outnum: None,
                    tx: None,
                    txid: None,
                }),
            );
        }
    };

    let amount = AmountOrAll::Amount(Amount::from_sat(100_000));
    let announce = params.private;
    
    let request = FundchannelRequest {
        id: node_id,
        amount,
        feerate: None,
        announce: announce,
        minconf: None,
        mindepth: None,
        utxos: None,
        push_msat: None,
        close_to: None,
        request_amt: None,
        compact_lease: None,
        reserve: None,
        channel_type: None,
    };

    
    let mut client_guard = client.lock().await;
    match client_guard.call(cln_rpc::Request::FundChannel(request)).await {
        Ok(cln_rpc::Response::FundChannel(response)) => {
            (
                StatusCode::OK,
                Json(ChannelOpenResponse {
                    status: "OK".to_string(),
                    reason: None,
                    mindepth: Some(response.mindepth.unwrap()),
                    channel_id: Some(response.channel_id),
                    outnum: Some(response.outnum),
                    tx: Some(response.tx),
                    txid: Some(response.txid),
                }),
            )
        }
        Ok(_) => {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ChannelOpenResponse {
                    status: "ERROR".to_string(),
                    reason: Some("Unexpected response type".to_string()),
                    mindepth: None,
                    channel_id: None,
                    outnum: None,
                    tx: None,
                    txid: None,
                }),
            )
        }
        Err(e) => {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ChannelOpenResponse {
                    status: "ERROR".to_string(),
                    reason: Some(format!("Failed to open channel: {}", e)),
                    mindepth: None,
                    channel_id: None,
                    outnum: None,
                    tx: None,
                    txid: None,
                }),
            )
        }
    }
}

async fn withdraw(
    State(client): State<SharedClient>,
    Query(params): Query<WithdrawParams>,
) -> (StatusCode, Json<WithdrawResponse>) {
    // Verify k1 token
    if params.k1 != "dontknow" {
        return (
            StatusCode::BAD_REQUEST,
            Json(WithdrawResponse {
                status: "ERROR".to_string(),
                reason: Some("Invalid k1".to_string()),
            }),
        );
    }

    // Create the withdraw request using CLN's pay command
    let request = cln_rpc::model::requests::PayRequest {
        bolt11: params.pr.clone(),
        amount_msat: None,  // Use amount from invoice
        label: None,
        riskfactor: None,
        maxfeepercent: None,
        retry_for: None,
        maxdelay: None,
        exemptfee: None,
        localinvreqid: None,
        exclude: None,
        maxfee: None,
        description: Some("LNURL withdraw".to_string()),
        partial_msat: None,
    };

    let mut client_guard = client.lock().await;
    match client_guard.call(cln_rpc::Request::Pay(request)).await {
        Ok(cln_rpc::Response::Pay(response)) => {
            (
                StatusCode::OK,
                Json(WithdrawResponse {
                    status: "OK".to_string(),
                    reason: None,
                }),
            )
        }
        Ok(_) => {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(WithdrawResponse {
                    status: "ERROR".to_string(),
                    reason: Some("Unexpected response type".to_string()),
                }),
            )
        }
        Err(e) => {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(WithdrawResponse {
                    status: "ERROR".to_string(),
                    reason: Some(format!("Payment failed: {}", e)),
                }),
            )
        }
    }
}

const REQUESTCHANNELTAG: &str = "channelRequest";
const WITHDRAWCHANNELTAG: &str = "withdrawRequest";
const PUB_KEY: &str = "027abed8fa24a7adb86d322e88c5ba76ab9f56d6c935314c01dd3416f47c9d8364";
const IP_ADDRESS: &str = "127.0.0.1:49735";

#[derive(Debug, Clone, Serialize)]
struct ChannelRequestResponse {
    uri: String,       // node_key@ip:port
    callback: String,  // second-level URL to trigger OpenChannel
    k1: String,        // wallet identifier
    tag: &'static str,
}

#[derive(Debug, Clone, Serialize)]
struct WithdrawRequestResponse {
    callback: String,
    k1: String,
    tag: &'static str,
    defaultDescription: String,
    minWithdrawable: u64,
    maxWithdrawable: u64,
}

#[derive(Serialize)]
struct ChannelOpenResponse {
    status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    pub mindepth: Option<u32>,
    pub channel_id: Option<Sha256>,
    pub outnum: Option<u32>,
    pub tx: Option<String>,
    pub txid: Option<String>,
}

#[derive(Serialize)]
struct WithdrawResponse {
    status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}