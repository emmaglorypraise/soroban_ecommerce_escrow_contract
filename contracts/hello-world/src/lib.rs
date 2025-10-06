#![no_std]
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, token, Address, Env, String, Vec,
};

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum EscrowError {
    AlreadyInitialized = 1,
    NotInitialized = 2,
    Unauthorized = 3,
    EscrowNotFound = 4,
    InvalidInput = 5,
    MismatchedArrays = 6,
    NoMilestones = 7,
    NegativeAmount = 8,
    ArithmeticOverflow = 9,
    EscrowNotActive = 10,
    InvalidMilestoneIndex = 11,
    MilestoneAlreadyProcessed = 12,
    OnlyBuyerOrSeller = 13,
    CanOnlyDisputeActive = 14,
    EscrowNotDisputed = 15,
    InvalidDistribution = 16,
    CanOnlyRefundActive = 17,
    CannotRefundAfterRelease = 18,
    NoAutoReleaseSet = 19,
    TooEarlyForAutoRelease = 20,
    DisputedEscrow = 21,
    CannotCancelCompleted = 22,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[contracttype]
pub enum EscrowStatus {
    Active = 0,
    Completed = 1,
    Disputed = 2,
    Refunded = 3,
    Cancelled = 4,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[contracttype]
pub enum MilestoneStatus {
    Pending = 0,
    Released = 1,
    Disputed = 2,
}

#[derive(Clone, Debug)]
#[contracttype]
pub struct Milestone {
    pub amount: i128,
    pub status: MilestoneStatus,
    pub description: String,
}

#[contracttype]
pub struct EscrowDetails {
    pub buyer: Address,
    pub seller: Address,
    pub token: Address,
    pub total_amount: i128,
    pub released_amount: i128,
    pub status: EscrowStatus,
    pub milestones: Vec<Milestone>,
    pub dispute_reason: String,
    pub dispute_raised_by: Option<Address>,
    pub auto_release_time: Option<u64>,
}

#[contracttype]
pub enum DataKey {
    EscrowCounter,
    Escrow(u64),
    Admin,
}

#[contract]
pub struct EscrowContract;

// Helper functions for admin access control
fn get_admin(env: &Env) -> Result<Address, EscrowError> {
    env.storage()
        .instance()
        .get(&DataKey::Admin)
        .ok_or(EscrowError::NotInitialized)
}

fn assert_only_admin(env: &Env) -> Result<(), EscrowError> {
    let admin = get_admin(env)?;
    admin.require_auth();
    Ok(())
}

#[contractimpl]
impl EscrowContract {
    /// Initialize the contract with an admin
    pub fn initialize(env: Env, admin: Address) -> Result<(), EscrowError> {
        admin.require_auth();
        
        if env.storage().instance().has(&DataKey::Admin) {
            return Err(EscrowError::AlreadyInitialized);
        }
        
        env.storage().instance().set(&DataKey::Admin, &admin);
        env.storage().instance().set(&DataKey::EscrowCounter, &0u64);
        Ok(())
    }

    /// Update admin
    pub fn update_admin(env: Env, new_admin: Address) -> Result<(), EscrowError> {
        assert_only_admin(&env)?;
        env.storage().instance().set(&DataKey::Admin, &new_admin);
        Ok(())
    }

    /// Create a new escrow with milestone-based payments
    pub fn create_escrow(
        env: Env,
        buyer: Address,
        seller: Address,
        token: Address,
        milestone_amounts: Vec<i128>,
        milestone_descriptions: Vec<String>,
    ) -> Result<u64, EscrowError> {
        buyer.require_auth();

        // Validate inputs
        if milestone_amounts.len() != milestone_descriptions.len() {
            return Err(EscrowError::MismatchedArrays);
        }
        
        if milestone_amounts.is_empty() {
            return Err(EscrowError::NoMilestones);
        }

        // Calculate total amount using checked arithmetic
        let mut total_amount: i128 = 0;
        for i in 0..milestone_amounts.len() {
            let amount = milestone_amounts.get(i).unwrap();
            if amount <= 0 {
                return Err(EscrowError::NegativeAmount);
            }
            total_amount = total_amount
                .checked_add(amount)
                .ok_or(EscrowError::ArithmeticOverflow)?;
        }

        // Get and increment counter
        let mut counter: u64 = env
            .storage()
            .instance()
            .get(&DataKey::EscrowCounter)
            .unwrap_or(0);
        
        let escrow_id = counter;
        counter = counter
            .checked_add(1)
            .ok_or(EscrowError::ArithmeticOverflow)?;
        env.storage().instance().set(&DataKey::EscrowCounter, &counter);

        // Create milestones
        let mut milestones = Vec::new(&env);
        for i in 0..milestone_amounts.len() {
            milestones.push_back(Milestone {
                amount: milestone_amounts.get(i).unwrap(),
                status: MilestoneStatus::Pending,
                description: milestone_descriptions.get(i).unwrap().clone(),
            });
        }

        // Create escrow details
        let escrow = EscrowDetails {
            buyer: buyer.clone(),
            seller: seller.clone(),
            token: token.clone(),
            total_amount,
            released_amount: 0,
            status: EscrowStatus::Active,
            milestones,
            dispute_reason: String::from_str(&env, ""),
            dispute_raised_by: None,
            auto_release_time: None,
        };

        // Store escrow BEFORE external call (Check-Effect-Interaction pattern)
        env.storage()
            .persistent()
            .set(&DataKey::Escrow(escrow_id), &escrow);

        // Transfer tokens from buyer to contract
        let token_client = token::Client::new(&env, &token);
        token_client.transfer(&buyer, &env.current_contract_address(), &total_amount);

        Ok(escrow_id)
    }

    /// Release a specific milestone payment to seller
    pub fn release_milestone(
        env: Env,
        escrow_id: u64,
        milestone_index: u32,
    ) -> Result<(), EscrowError> {
        let mut escrow: EscrowDetails = env
            .storage()
            .persistent()
            .get(&DataKey::Escrow(escrow_id))
            .ok_or(EscrowError::EscrowNotFound)?;

        // Only buyer can release funds
        escrow.buyer.require_auth();

        // Validate escrow status
        if escrow.status != EscrowStatus::Active {
            return Err(EscrowError::EscrowNotActive);
        }

        // Get milestone
        let mut milestone = escrow
            .milestones
            .get(milestone_index)
            .ok_or(EscrowError::InvalidMilestoneIndex)?;

        if milestone.status != MilestoneStatus::Pending {
            return Err(EscrowError::MilestoneAlreadyProcessed);
        }

        // Update milestone status BEFORE external call
        milestone.status = MilestoneStatus::Released;
        escrow.milestones.set(milestone_index, milestone.clone());

        // Update released amount using checked arithmetic
        escrow.released_amount = escrow
            .released_amount
            .checked_add(milestone.amount)
            .ok_or(EscrowError::ArithmeticOverflow)?;

        // Check if all milestones are completed
        let mut all_completed = true;
        for i in 0..escrow.milestones.len() {
            let m = escrow.milestones.get(i).unwrap();
            if m.status == MilestoneStatus::Pending {
                all_completed = false;
                break;
            }
        }

        if all_completed {
            escrow.status = EscrowStatus::Completed;
        }

        // Store updated escrow BEFORE external call
        env.storage()
            .persistent()
            .set(&DataKey::Escrow(escrow_id), &escrow);

        // Transfer tokens to seller
        let token_client = token::Client::new(&env, &escrow.token);
        token_client.transfer(
            &env.current_contract_address(),
            &escrow.seller,
            &milestone.amount,
        );

        Ok(())
    }

    /// Raise a dispute - buyer or seller
    pub fn raise_dispute(
        env: Env,
        escrow_id: u64,
        reason: String,
        caller: Address,
    ) -> Result<(), EscrowError> {
        let mut escrow: EscrowDetails = env
            .storage()
            .persistent()
            .get(&DataKey::Escrow(escrow_id))
            .ok_or(EscrowError::EscrowNotFound)?;

        // Verify caller is either buyer or seller
        if caller != escrow.buyer && caller != escrow.seller {
            return Err(EscrowError::OnlyBuyerOrSeller);
        }

        // Require authentication from caller
        caller.require_auth();

        if escrow.status != EscrowStatus::Active {
            return Err(EscrowError::CanOnlyDisputeActive);
        }

        // Update state
        escrow.status = EscrowStatus::Disputed;
        escrow.dispute_reason = reason;
        escrow.dispute_raised_by = Some(caller);

        env.storage()
            .persistent()
            .set(&DataKey::Escrow(escrow_id), &escrow);

        Ok(())
    }

    /// Resolve dispute by admin (can be replaced with DAO in production)
    pub fn resolve_dispute(
        env: Env,
        escrow_id: u64,
        release_to_seller: i128,
        refund_to_buyer: i128,
    ) -> Result<(), EscrowError> {
        assert_only_admin(&env)?;

        let mut escrow: EscrowDetails = env
            .storage()
            .persistent()
            .get(&DataKey::Escrow(escrow_id))
            .ok_or(EscrowError::EscrowNotFound)?;

        if escrow.status != EscrowStatus::Disputed {
            return Err(EscrowError::EscrowNotDisputed);
        }

        // Calculate remaining funds using checked arithmetic
        let remaining = escrow
            .total_amount
            .checked_sub(escrow.released_amount)
            .ok_or(EscrowError::ArithmeticOverflow)?;

        // Validate amounts
        if release_to_seller < 0 || refund_to_buyer < 0 {
            return Err(EscrowError::NegativeAmount);
        }

        let total_distribution = release_to_seller
            .checked_add(refund_to_buyer)
            .ok_or(EscrowError::ArithmeticOverflow)?;

        if total_distribution != remaining {
            return Err(EscrowError::InvalidDistribution);
        }

        // Update state BEFORE external calls
        escrow.status = EscrowStatus::Completed;
        escrow.released_amount = escrow.total_amount;
        env.storage()
            .persistent()
            .set(&DataKey::Escrow(escrow_id), &escrow);

        let token_client = token::Client::new(&env, &escrow.token);

        // Transfer funds
        if release_to_seller > 0 {
            token_client.transfer(
                &env.current_contract_address(),
                &escrow.seller,
                &release_to_seller,
            );
        }

        if refund_to_buyer > 0 {
            token_client.transfer(
                &env.current_contract_address(),
                &escrow.buyer,
                &refund_to_buyer,
            );
        }

        Ok(())
    }

    /// Full refund to buyer (seller or admin can initiate)
    pub fn refund(env: Env, escrow_id: u64, caller: Address) -> Result<(), EscrowError> {
        let mut escrow: EscrowDetails = env
            .storage()
            .persistent()
            .get(&DataKey::Escrow(escrow_id))
            .ok_or(EscrowError::EscrowNotFound)?;

        // Verify caller is seller or admin
        let admin = get_admin(&env)?;
        if caller != escrow.seller && caller != admin {
            return Err(EscrowError::Unauthorized);
        }

        // Require authentication from caller
        caller.require_auth();

        if escrow.status != EscrowStatus::Active {
            return Err(EscrowError::CanOnlyRefundActive);
        }

        if escrow.released_amount > 0 {
            return Err(EscrowError::CannotRefundAfterRelease);
        }

        // Update state BEFORE external call
        escrow.status = EscrowStatus::Refunded;
        env.storage()
            .persistent()
            .set(&DataKey::Escrow(escrow_id), &escrow);

        // Refund buyer
        let token_client = token::Client::new(&env, &escrow.token);
        token_client.transfer(
            &env.current_contract_address(),
            &escrow.buyer,
            &escrow.total_amount,
        );

        Ok(())
    }

    /// Buyer sets a unix timestamp after which remaining funds can auto-release
    pub fn set_auto_release_time(
        env: Env,
        escrow_id: u64,
        when_unix_secs: u64,
    ) -> Result<(), EscrowError> {
        let mut escrow: EscrowDetails = env
            .storage()
            .persistent()
            .get(&DataKey::Escrow(escrow_id))
            .ok_or(EscrowError::EscrowNotFound)?;

        escrow.buyer.require_auth();

        if escrow.status != EscrowStatus::Active {
            return Err(EscrowError::EscrowNotActive);
        }

        escrow.auto_release_time = Some(when_unix_secs);
        env.storage()
            .persistent()
            .set(&DataKey::Escrow(escrow_id), &escrow);

        Ok(())
    }

    /// Anyone can trigger auto-release if deadline passed and no dispute
    pub fn try_auto_release(env: Env, escrow_id: u64) -> Result<(), EscrowError> {
        let mut escrow: EscrowDetails = env
            .storage()
            .persistent()
            .get(&DataKey::Escrow(escrow_id))
            .ok_or(EscrowError::EscrowNotFound)?;

        if escrow.status != EscrowStatus::Active {
            return Err(EscrowError::EscrowNotActive);
        }

        if escrow.dispute_raised_by.is_some() {
            return Err(EscrowError::DisputedEscrow);
        }

        let deadline = escrow
            .auto_release_time
            .ok_or(EscrowError::NoAutoReleaseSet)?;

        let now = env.ledger().timestamp();
        if now < deadline {
            return Err(EscrowError::TooEarlyForAutoRelease);
        }

        // Complete escrow & mark all pending milestones as released
        let remaining = escrow
            .total_amount
            .checked_sub(escrow.released_amount)
            .ok_or(EscrowError::ArithmeticOverflow)?;

        for i in 0..escrow.milestones.len() {
            let mut m = escrow.milestones.get(i).unwrap();
            if m.status == MilestoneStatus::Pending {
                m.status = MilestoneStatus::Released;
                escrow.milestones.set(i, m.clone());
            }
        }

        escrow.released_amount = escrow.total_amount;
        escrow.status = EscrowStatus::Completed;
        env.storage()
            .persistent()
            .set(&DataKey::Escrow(escrow_id), &escrow);

        if remaining > 0 {
            let token_client = token::Client::new(&env, &escrow.token);
            token_client.transfer(
                &env.current_contract_address(),
                &escrow.seller,
                &remaining,
            );
        }

        Ok(())
    }

    /// Admin emergency cancel - refunds remaining funds to buyer
    pub fn emergency_cancel(env: Env, escrow_id: u64) -> Result<(), EscrowError> {
        assert_only_admin(&env)?;

        let mut escrow: EscrowDetails = env
            .storage()
            .persistent()
            .get(&DataKey::Escrow(escrow_id))
            .ok_or(EscrowError::EscrowNotFound)?;

        if escrow.status != EscrowStatus::Active && escrow.status != EscrowStatus::Disputed {
            return Err(EscrowError::CannotCancelCompleted);
        }

        let remaining = escrow
            .total_amount
            .checked_sub(escrow.released_amount)
            .ok_or(EscrowError::ArithmeticOverflow)?;

        escrow.status = EscrowStatus::Cancelled;
        env.storage()
            .persistent()
            .set(&DataKey::Escrow(escrow_id), &escrow);

        if remaining > 0 {
            let token_client = token::Client::new(&env, &escrow.token);
            token_client.transfer(
                &env.current_contract_address(),
                &escrow.buyer,
                &remaining,
            );
        }

        Ok(())
    }

    /// Get escrow details
    pub fn get_escrow(env: Env, escrow_id: u64) -> Result<EscrowDetails, EscrowError> {
        env.storage()
            .persistent()
            .get(&DataKey::Escrow(escrow_id))
            .ok_or(EscrowError::EscrowNotFound)
    }

    /// Get total number of escrows
    pub fn get_escrow_count(env: Env) -> u64 {
        env.storage()
            .instance()
            .get(&DataKey::EscrowCounter)
            .unwrap_or(0)
    }
}

mod test;