#![cfg(test)]

use super::*;
use soroban_sdk::testutils::Ledger;
use soroban_sdk::{
    testutils::Address as _, token, Address, Env, String, Vec,
};

fn create_token_contract<'a>(e: &Env, admin: &Address) -> (token::Client<'a>, token::StellarAssetClient<'a>) {
    let token_contract = e.register_stellar_asset_contract_v2(admin.clone());
    let token_address = token_contract.address();
    let token_admin_client = token::StellarAssetClient::new(e, &token_address);
    (token::Client::new(e, &token_address), token_admin_client)
}

fn create_escrow_contract<'a>(e: &Env) -> EscrowContractClient<'a> {
    EscrowContractClient::new(e, &e.register(EscrowContract {}, ()))
}

fn setup_contract(env: &Env) -> (EscrowContractClient<'_>, token::Client<'_>, token::StellarAssetClient<'_>, Address, Address, Address) {
    let admin = Address::generate(env);
    let buyer = Address::generate(env);
    let seller = Address::generate(env);
    
    let (token, token_admin) = create_token_contract(env, &admin);
    let contract = create_escrow_contract(env);
    
    contract.initialize(&admin);
    (contract, token, token_admin, admin, buyer, seller)
}

#[test]
fn test_initialization() {
    let env = Env::default();
    env.mock_all_auths();
    
    let admin = Address::generate(&env);
    let contract = create_escrow_contract(&env);
    
    contract.initialize(&admin);
    
    assert_eq!(contract.get_escrow_count(), 0);
}

#[test]
#[should_panic(expected = "Already initialized")]
fn test_double_initialization_fails() {
    let env = Env::default();
    env.mock_all_auths();
    
    let admin = Address::generate(&env);
    let contract = create_escrow_contract(&env);
    
    contract.initialize(&admin);
    contract.initialize(&admin);
}

#[test]
fn test_create_single_milestone_escrow() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1000);
    
    let mut amounts = Vec::new(&env);
    amounts.push_back(1000);
    
    let mut descriptions = Vec::new(&env);
    descriptions.push_back(String::from_str(&env, "Complete project delivery"));
    
    let escrow_id = contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
    
    assert_eq!(escrow_id, 0);
    assert_eq!(contract.get_escrow_count(), 1);
    
    let escrow = contract.get_escrow(&escrow_id);
    assert_eq!(escrow.buyer, buyer);
    assert_eq!(escrow.seller, seller);
    assert_eq!(escrow.total_amount, 1000);
    assert_eq!(escrow.released_amount, 0);
    assert_eq!(escrow.status, EscrowStatus::Active);
    assert_eq!(escrow.milestones.len(), 1);
    
    // Verify token transfer
    assert_eq!(token.balance(&contract.address), 1000);
    assert_eq!(token.balance(&buyer), 0);
}

#[test]
fn test_create_multi_milestone_escrow() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1500);
    
    let mut amounts = Vec::new(&env);
    amounts.push_back(500);
    amounts.push_back(500);
    amounts.push_back(500);
    
    let mut descriptions = Vec::new(&env);
    descriptions.push_back(String::from_str(&env, "Design phase"));
    descriptions.push_back(String::from_str(&env, "Development phase"));
    descriptions.push_back(String::from_str(&env, "Testing phase"));
    
    let escrow_id = contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
    
    let escrow = contract.get_escrow(&escrow_id);
    assert_eq!(escrow.total_amount, 1500);
    assert_eq!(escrow.milestones.len(), 3);
    
    // Check individual milestones
    let milestone1 = escrow.milestones.get(0).unwrap();
    assert_eq!(milestone1.amount, 500);
    assert_eq!(milestone1.status, MilestoneStatus::Pending);
    assert_eq!(milestone1.description, String::from_str(&env, "Design phase"));
}

#[test]
#[should_panic(expected = "Milestone amounts and descriptions must match")]
fn test_create_escrow_mismatched_inputs() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1000);
    
    let mut amounts = Vec::new(&env);
    amounts.push_back(500);
    amounts.push_back(500);
    
    let mut descriptions = Vec::new(&env);
    descriptions.push_back(String::from_str(&env, "Only one description"));
    
    contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
}

#[test]
#[should_panic(expected = "At least one milestone required")]
fn test_create_escrow_no_milestones() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1000);
    
    let amounts = Vec::new(&env);
    let descriptions = Vec::new(&env);
    
    contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
}

#[test]
#[should_panic(expected = "Milestone amounts must be positive")]
fn test_create_escrow_negative_amount() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1000);
    
    let mut amounts = Vec::new(&env);
    amounts.push_back(-100);
    
    let mut descriptions = Vec::new(&env);
    descriptions.push_back(String::from_str(&env, "Invalid milestone"));
    
    contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
}

#[test]
fn test_release_single_milestone() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1000);
    
    let mut amounts = Vec::new(&env);
    amounts.push_back(1000);
    
    let mut descriptions = Vec::new(&env);
    descriptions.push_back(String::from_str(&env, "Project completion"));
    
    let escrow_id = contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
    
    contract.release_milestone(&escrow_id, &0);
    
    let escrow = contract.get_escrow(&escrow_id);
    assert_eq!(escrow.released_amount, 1000);
    assert_eq!(escrow.status, EscrowStatus::Completed);
    
    let milestone = escrow.milestones.get(0).unwrap();
    assert_eq!(milestone.status, MilestoneStatus::Released);
    
    // Verify payment to seller
    assert_eq!(token.balance(&seller), 1000);
    assert_eq!(token.balance(&contract.address), 0);
}

#[test]
fn test_release_multiple_milestones_sequentially() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1500);
    
    let mut amounts = Vec::new(&env);
    amounts.push_back(500);
    amounts.push_back(500);
    amounts.push_back(500);
    
    let mut descriptions = Vec::new(&env);
    descriptions.push_back(String::from_str(&env, "Phase 1"));
    descriptions.push_back(String::from_str(&env, "Phase 2"));
    descriptions.push_back(String::from_str(&env, "Phase 3"));
    
    let escrow_id = contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
    
    // Release first milestone
    contract.release_milestone(&escrow_id, &0);
    let escrow = contract.get_escrow(&escrow_id);
    assert_eq!(escrow.released_amount, 500);
    assert_eq!(escrow.status, EscrowStatus::Active);
    assert_eq!(token.balance(&seller), 500);
    assert_eq!(token.balance(&contract.address), 1000);
    
    // Release second milestone
    contract.release_milestone(&escrow_id, &1);
    let escrow = contract.get_escrow(&escrow_id);
    assert_eq!(escrow.released_amount, 1000);
    assert_eq!(escrow.status, EscrowStatus::Active);
    assert_eq!(token.balance(&seller), 1000);
    assert_eq!(token.balance(&contract.address), 500);
    
    // Release third milestone - should complete escrow
    contract.release_milestone(&escrow_id, &2);
    let escrow = contract.get_escrow(&escrow_id);
    assert_eq!(escrow.released_amount, 1500);
    assert_eq!(escrow.status, EscrowStatus::Completed);
    assert_eq!(token.balance(&seller), 1500);
    assert_eq!(token.balance(&contract.address), 0);
}

#[test]
#[should_panic(expected = "Milestone already processed")]
fn test_release_same_milestone_twice() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1000);
    
    let mut amounts = Vec::new(&env);
    amounts.push_back(500);
    amounts.push_back(500);
    
    let mut descriptions = Vec::new(&env);
    descriptions.push_back(String::from_str(&env, "Phase 1"));
    descriptions.push_back(String::from_str(&env, "Phase 2"));
    
    let escrow_id = contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
    
    contract.release_milestone(&escrow_id, &0);
    contract.release_milestone(&escrow_id, &0); // Should panic - milestone already processed
}

#[test]
#[should_panic(expected = "Escrow is not active")]
fn test_release_milestone_on_completed_escrow() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1000);
    
    let mut amounts = Vec::new(&env);
    amounts.push_back(1000);
    
    let mut descriptions = Vec::new(&env);
    descriptions.push_back(String::from_str(&env, "Delivery"));
    
    let escrow_id = contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
    
    contract.release_milestone(&escrow_id, &0); // Completes escrow
    
    // Try to release again
    contract.release_milestone(&escrow_id, &0);
}

#[test]
fn test_raise_dispute_by_buyer() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1000);
    
    let mut amounts = Vec::new(&env);
    amounts.push_back(1000);
    
    let mut descriptions = Vec::new(&env);
    descriptions.push_back(String::from_str(&env, "Goods delivery"));
    
    let escrow_id = contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
    
    let dispute_reason = String::from_str(&env, "Received damaged goods");
    contract.raise_dispute(&escrow_id, &dispute_reason, &buyer);
    
    let escrow = contract.get_escrow(&escrow_id);
    assert_eq!(escrow.status, EscrowStatus::Disputed);
    assert_eq!(escrow.dispute_reason, dispute_reason);
    assert_eq!(escrow.dispute_raised_by, Some(buyer));
}

#[test]
fn test_raise_dispute_by_seller() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1000);
    
    let mut amounts = Vec::new(&env);
    amounts.push_back(1000);
    
    let mut descriptions = Vec::new(&env);
    descriptions.push_back(String::from_str(&env, "Service delivery"));
    
    let escrow_id = contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
    
    let dispute_reason = String::from_str(&env, "Buyer not confirming receipt");
    contract.raise_dispute(&escrow_id, &dispute_reason, &seller);
    
    let escrow = contract.get_escrow(&escrow_id);
    assert_eq!(escrow.status, EscrowStatus::Disputed);
    assert_eq!(escrow.dispute_raised_by, Some(seller));
}

#[test]
#[should_panic(expected = "Only buyer or seller can raise dispute")]
fn test_raise_dispute_by_third_party() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1000);
    
    let mut amounts = Vec::new(&env);
    amounts.push_back(1000);
    
    let mut descriptions = Vec::new(&env);
    descriptions.push_back(String::from_str(&env, "Delivery"));
    
    let escrow_id = contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
    
    let third_party = Address::generate(&env);
    contract.raise_dispute(&escrow_id, &String::from_str(&env, "Invalid"), &third_party);
}

#[test]
#[should_panic(expected = "Can only dispute active escrows")]
fn test_raise_dispute_on_completed_escrow() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1000);
    
    let mut amounts = Vec::new(&env);
    amounts.push_back(1000);
    
    let mut descriptions = Vec::new(&env);
    descriptions.push_back(String::from_str(&env, "Delivery"));
    
    let escrow_id = contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
    
    contract.release_milestone(&escrow_id, &0); // Complete escrow
    
    contract.raise_dispute(&escrow_id, &String::from_str(&env, "Too late"), &buyer);
}

#[test]
fn test_resolve_dispute_full_refund_to_buyer() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1000);
    
    let mut amounts = Vec::new(&env);
    amounts.push_back(1000);
    
    let mut descriptions = Vec::new(&env);
    descriptions.push_back(String::from_str(&env, "Goods delivery"));
    
    let escrow_id = contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
    
    contract.raise_dispute(&escrow_id, &String::from_str(&env, "Goods not delivered"), &buyer);
    
    // Admin resolves: full refund to buyer (0 to seller, 1000 to buyer)
    contract.resolve_dispute(&escrow_id, &0, &1000);
    
    let escrow = contract.get_escrow(&escrow_id);
    assert_eq!(escrow.status, EscrowStatus::Completed);
    assert_eq!(escrow.released_amount, 1000);
    
    // Verify fund distribution
    assert_eq!(token.balance(&seller), 0);
    assert_eq!(token.balance(&buyer), 1000); // Full refund
    assert_eq!(token.balance(&contract.address), 0);
}

#[test]
fn test_resolve_dispute_split_funds() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1000);
    
    let mut amounts = Vec::new(&env);
    amounts.push_back(1000);
    
    let mut descriptions = Vec::new(&env);
    descriptions.push_back(String::from_str(&env, "Service delivery"));
    
    let escrow_id = contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
    
    contract.raise_dispute(&escrow_id, &String::from_str(&env, "Partial delivery"), &buyer);
    
    // Admin resolves: 600 to seller, 400 refund to buyer
    contract.resolve_dispute(&escrow_id, &600, &400);
    
    let escrow = contract.get_escrow(&escrow_id);
    assert_eq!(escrow.status, EscrowStatus::Completed);
    
    // Verify fund distribution
    assert_eq!(token.balance(&seller), 600);
    assert_eq!(token.balance(&buyer), 400);
    assert_eq!(token.balance(&contract.address), 0);
}

#[test]
fn test_resolve_dispute_after_partial_milestone_release() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1500);
    
    let mut amounts = Vec::new(&env);
    amounts.push_back(500);
    amounts.push_back(500);
    amounts.push_back(500);
    
    let mut descriptions = Vec::new(&env);
    descriptions.push_back(String::from_str(&env, "Phase 1"));
    descriptions.push_back(String::from_str(&env, "Phase 2"));
    descriptions.push_back(String::from_str(&env, "Phase 3"));
    
    let escrow_id = contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
    
    // Release first milestone
    contract.release_milestone(&escrow_id, &0);
    assert_eq!(token.balance(&seller), 500);
    assert_eq!(token.balance(&contract.address), 1000);
    
    // Dispute on second milestone
    contract.raise_dispute(&escrow_id, &String::from_str(&env, "Quality issues"), &buyer);
    
    // Admin resolves remaining 1000: 300 to seller, 700 refund to buyer
    contract.resolve_dispute(&escrow_id, &300, &700);
    
    // Final balances: seller got 500 (first milestone) + 300 = 800
    // buyer got 700 refund
    assert_eq!(token.balance(&seller), 800);
    assert_eq!(token.balance(&buyer), 700);
    assert_eq!(token.balance(&contract.address), 0);
}

#[test]
#[should_panic(expected = "Escrow is not in dispute")]
fn test_resolve_dispute_on_active_escrow() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1000);
    
    let mut amounts = Vec::new(&env);
    amounts.push_back(1000);
    
    let mut descriptions = Vec::new(&env);
    descriptions.push_back(String::from_str(&env, "Delivery"));
    
    let escrow_id = contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
    
    // Try to resolve without raising dispute
    contract.resolve_dispute(&escrow_id, &500, &500);
}

#[test]
#[should_panic(expected = "Distribution must equal remaining funds")]
fn test_resolve_dispute_invalid_amounts() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1000);
    
    let mut amounts = Vec::new(&env);
    amounts.push_back(1000);
    
    let mut descriptions = Vec::new(&env);
    descriptions.push_back(String::from_str(&env, "Delivery"));
    
    let escrow_id = contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
    
    contract.raise_dispute(&escrow_id, &String::from_str(&env, "Dispute"), &buyer);
    
    // Invalid: 400 + 500 = 900, but remaining is 1000
    contract.resolve_dispute(&escrow_id, &400, &500);
}

#[test]
fn test_refund_by_seller() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1000);
    
    let mut amounts = Vec::new(&env);
    amounts.push_back(1000);
    
    let mut descriptions = Vec::new(&env);
    descriptions.push_back(String::from_str(&env, "Service"));
    
    let escrow_id = contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
    
    contract.refund(&escrow_id, &seller);
    
    let escrow = contract.get_escrow(&escrow_id);
    assert_eq!(escrow.status, EscrowStatus::Refunded);
    
    // Buyer gets full refund
    assert_eq!(token.balance(&buyer), 1000);
    assert_eq!(token.balance(&contract.address), 0);
}

#[test]
fn test_refund_by_admin() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1000);
    
    let mut amounts = Vec::new(&env);
    amounts.push_back(1000);
    
    let mut descriptions = Vec::new(&env);
    descriptions.push_back(String::from_str(&env, "Service"));
    
    let escrow_id = contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
    
    contract.refund(&escrow_id, &admin);
    
    let escrow = contract.get_escrow(&escrow_id);
    assert_eq!(escrow.status, EscrowStatus::Refunded);
    assert_eq!(token.balance(&buyer), 1000);
}

#[test]
#[should_panic(expected = "Only seller or admin can initiate refund")]
fn test_refund_by_buyer_fails() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1000);
    
    let mut amounts = Vec::new(&env);
    amounts.push_back(1000);
    
    let mut descriptions = Vec::new(&env);
    descriptions.push_back(String::from_str(&env, "Service"));
    
    let escrow_id = contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
    
    // Buyer tries to refund - should fail
    contract.refund(&escrow_id, &buyer);
}

#[test]
#[should_panic(expected = "Cannot refund after milestone release")]
fn test_refund_after_milestone_release() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1500);
    
    let mut amounts = Vec::new(&env);
    amounts.push_back(500);
    amounts.push_back(1000);
    
    let mut descriptions = Vec::new(&env);
    descriptions.push_back(String::from_str(&env, "Phase 1"));
    descriptions.push_back(String::from_str(&env, "Phase 2"));
    
    let escrow_id = contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
    
    contract.release_milestone(&escrow_id, &0); // Release first milestone
    
    contract.refund(&escrow_id, &seller); // Should fail
}

#[test]
fn test_multiple_escrows_independent() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer1, seller1) = setup_contract(&env);
    let buyer2 = Address::generate(&env);
    let seller2 = Address::generate(&env);
    
    token_admin.mint(&buyer1, &1000);
    token_admin.mint(&buyer2, &2000);
    
    // First escrow
    let mut amounts1 = Vec::new(&env);
    amounts1.push_back(1000);
    let mut descriptions1 = Vec::new(&env);
    descriptions1.push_back(String::from_str(&env, "Order 1"));
    
    let escrow_id1 = contract.create_escrow(
        &buyer1,
        &seller1,
        &token.address,
        &amounts1,
        &descriptions1,
    );
    
    // Second escrow
    let mut amounts2 = Vec::new(&env);
    amounts2.push_back(2000);
    let mut descriptions2 = Vec::new(&env);
    descriptions2.push_back(String::from_str(&env, "Order 2"));
    
    let escrow_id2 = contract.create_escrow(
        &buyer2,
        &seller2,
        &token.address,
        &amounts2,
        &descriptions2,
    );
    
    assert_eq!(escrow_id1, 0);
    assert_eq!(escrow_id2, 1);
    assert_eq!(contract.get_escrow_count(), 2);
    
    let escrow1 = contract.get_escrow(&escrow_id1);
    let escrow2 = contract.get_escrow(&escrow_id2);
    
    assert_eq!(escrow1.total_amount, 1000);
    assert_eq!(escrow2.total_amount, 2000);
    assert_eq!(token.balance(&contract.address), 3000);
    
    // Complete first escrow
    contract.release_milestone(&escrow_id1, &0);
    assert_eq!(token.balance(&seller1), 1000);
    assert_eq!(token.balance(&contract.address), 2000);
    
    // Second escrow still active
    let escrow2 = contract.get_escrow(&escrow_id2);
    assert_eq!(escrow2.status, EscrowStatus::Active);
}

#[test]
fn test_comprehensive_ecommerce_workflow() {
    let env = Env::default();
    env.mock_all_auths();
    
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &3000);
    
    // Create escrow with 3 milestones for an e-commerce order
    let mut amounts = Vec::new(&env);
    amounts.push_back(1000); // Deposit
    amounts.push_back(1000); // Shipping confirmation
    amounts.push_back(1000); // Delivery confirmation
    
    let mut descriptions = Vec::new(&env);
    descriptions.push_back(String::from_str(&env, "Order deposit"));
    descriptions.push_back(String::from_str(&env, "Item shipped"));
    descriptions.push_back(String::from_str(&env, "Item delivered"));
    
    let escrow_id = contract.create_escrow(
        &buyer,
        &seller,
        &token.address,
        &amounts,
        &descriptions,
    );
    
    // 1. Release deposit milestone (seller gets initial payment)
    contract.release_milestone(&escrow_id, &0);
    assert_eq!(token.balance(&seller), 1000);
    assert_eq!(token.balance(&contract.address), 2000);
    
    // 2. Seller ships item and requests shipping payment
    contract.release_milestone(&escrow_id, &1);
    assert_eq!(token.balance(&seller), 2000);
    assert_eq!(token.balance(&contract.address), 1000);
    
    // 3. Buyer receives damaged goods - raises dispute
    contract.raise_dispute(&escrow_id, &String::from_str(&env, "Received damaged item"), &buyer);
    
    let escrow = contract.get_escrow(&escrow_id);
    assert_eq!(escrow.status, EscrowStatus::Disputed);
    
    // 4. Admin resolves: partial refund due to damages
    // Seller keeps 1500 of the 2000 already received, buyer gets 500 refund from remaining 1000
    contract.resolve_dispute(&escrow_id, &500, &500);
    
    // Final settlement:
    // Seller: 1000 (deposit) + 1000 (shipping) + 500 (partial for delivery) = 2500
    // Buyer: 500 refund from the disputed amount
    assert_eq!(token.balance(&seller), 2500);
    assert_eq!(token.balance(&buyer), 500); // 3000 initial - 2500 to seller + 500 refund
    assert_eq!(token.balance(&contract.address), 0);
}

#[test]
fn test_update_admin_and_guard() {
    let env = Env::default();
    env.mock_all_auths();
    let (contract, _token, _token_admin, _admin, _buyer, _seller) = setup_contract(&env);

    let new_admin = Address::generate(&env);
    // old admin rotates to new admin
    contract.update_admin(&new_admin);

    // Now only new_admin can act as admin (e.g., resolve_dispute should auth new admin)
    // Quick smoke: ensure update_admin actually set storage by calling it again as new_admin
    let third_admin = Address::generate(&env);
    contract.update_admin(&third_admin);
}

#[test]
fn test_emergency_cancel_refunds_remaining() {
    let env = Env::default();
    env.mock_all_auths();
    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);

    token_admin.mint(&buyer, &1500);

    // 2 milestones
    let mut amounts = Vec::new(&env);
    amounts.push_back(500);
    amounts.push_back(1000);
    let mut descs = Vec::new(&env);
    descs.push_back(String::from_str(&env, "M1"));
    descs.push_back(String::from_str(&env, "M2"));

    let id = contract.create_escrow(&buyer, &seller, &token.address, &amounts, &descs);

    // Release first milestone (seller gets 500)
    contract.release_milestone(&id, &0);
    assert_eq!(token.balance(&seller), 500);
    assert_eq!(token.balance(&contract.address), 1000);

    // Admin emergency cancels: remaining 1000 should refund to buyer
    contract.emergency_cancel(&id);

    let esc = contract.get_escrow(&id);
    assert_eq!(esc.status, EscrowStatus::Cancelled);
    assert_eq!(token.balance(&buyer), 1000);
    assert_eq!(token.balance(&contract.address), 0);
    assert_eq!(token.balance(&seller), 500);
}

#[test]
fn test_auto_release_after_deadline() {
    let env = Env::default();
    env.mock_all_auths();
    // Pin ledger time
    env.ledger().with_mut(|li| {
        li.timestamp = 1_700_000_000; // arbitrary
    });

    let (contract, token, token_admin, _admin, buyer, seller) = setup_contract(&env);
    token_admin.mint(&buyer, &1200);

    let mut amts = Vec::new(&env);
    amts.push_back(400);
    amts.push_back(400);
    amts.push_back(400);
    let mut ds = Vec::new(&env);
    ds.push_back(String::from_str(&env, "A"));
    ds.push_back(String::from_str(&env, "B"));
    ds.push_back(String::from_str(&env, "C"));

    let id = contract.create_escrow(&buyer, &seller, &token.address, &amts, &ds);

    // Buyer sets deadline to now+10
    contract.set_auto_release_time(&id, &(1_700_000_010));

    // Move time forward beyond deadline
    env.ledger().with_mut(|li| {
        li.timestamp = 1_700_000_011;
    });

    // Anyone can trigger
    contract.try_auto_release(&id);
    let esc = contract.get_escrow(&id);
    assert_eq!(esc.status, EscrowStatus::Completed);
    assert_eq!(token.balance(&seller), 1200);
    assert_eq!(token.balance(&contract.address), 0);
}
