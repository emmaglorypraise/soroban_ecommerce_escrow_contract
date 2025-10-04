#![no_std]
use soroban_sdk::{
    contract, contractimpl, contracttype, token, Address, Env, String, Vec,
};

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

// Helper to read & assert admin (macro-free “only_owner”)
fn get_admin(env: &Env) -> Address {
    env.storage().instance().get(&DataKey::Admin).expect("Admin not set")
}
fn assert_only_admin(env: &Env) {
    let admin = get_admin(env);
    admin.require_auth();
}

#[contractimpl]
impl EscrowContract {
    /// Initialize the contract with an admin
    pub fn initialize(env: Env, admin: Address) {
        admin.require_auth();
        if env.storage().instance().has(&DataKey::Admin) {
            panic!("Already initialized");
        }
        env.storage().instance().set(&DataKey::Admin, &admin);
        env.storage().instance().set(&DataKey::EscrowCounter, &0u64);
    }

    // Change Admin
    pub fn update_admin(env: Env, new_admin: Address) {
        assert_only_admin(&env);
        env.storage().instance().set(&DataKey::Admin, &new_admin);

    }

    /// Create a new escrow with milestone-based payments
    pub fn create_escrow(
        env: Env,
        buyer: Address,
        seller: Address,
        token: Address,
        milestone_amounts: Vec<i128>,
        milestone_descriptions: Vec<String>,
    ) -> u64 {
        buyer.require_auth();

        if milestone_amounts.len() != milestone_descriptions.len() {
            panic!("Milestone amounts and descriptions must match");
        }
        if milestone_amounts.is_empty() {
            panic!("At least one milestone required");
        }

        let mut total_amount: i128 = 0;
        for i in 0..milestone_amounts.len() {
            let amount = milestone_amounts.get(i).unwrap();
            if amount <= 0 {
                panic!("Milestone amounts must be positive");
            }
            total_amount = total_amount.checked_add(amount).expect("Total overflow");
        }

        let mut counter: u64 = env
            .storage()
            .instance()
            .get(&DataKey::EscrowCounter)
            .unwrap_or(0);

        let escrow_id = counter;
        counter = counter.checked_add(1).expect("Counter overflow");
        env.storage().instance().set(&DataKey::EscrowCounter, &counter);

        let mut milestones = Vec::new(&env);
        for i in 0..milestone_amounts.len() {
            milestones.push_back(Milestone {
                amount: milestone_amounts.get(i).unwrap(),
                status: MilestoneStatus::Pending,
                description: milestone_descriptions.get(i).unwrap().clone(),
            });
        }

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

        env.storage().persistent().set(&DataKey::Escrow(escrow_id), &escrow);

        // Token transfer
        let token_client = token::Client::new(&env, &token);
        token_client.transfer(&buyer, &env.current_contract_address(), &total_amount);

        escrow_id
    }

    /// Release a specific milestone payment to seller
    pub fn release_milestone(env: Env, escrow_id: u64, milestone_index: u32) {
        let mut escrow: EscrowDetails = env
            .storage()
            .persistent()
            .get(&DataKey::Escrow(escrow_id))
            .expect("Escrow not found");

        escrow.buyer.require_auth();

        if escrow.status != EscrowStatus::Active {
            panic!("Escrow is not active");
        }

        let mut milestone = escrow.milestones.get(milestone_index).expect("Bad milestone");
        if milestone.status != MilestoneStatus::Pending {
            panic!("Milestone already processed");
        }

        milestone.status = MilestoneStatus::Released;
        escrow.milestones.set(milestone_index, milestone.clone());
        escrow.released_amount = escrow.released_amount
            .checked_add(milestone.amount)
            .expect("Released overflow");

        // Complete if all done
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

        env.storage().persistent().set(&DataKey::Escrow(escrow_id), &escrow);

        let token_client = token::Client::new(&env, &escrow.token);
        token_client.transfer(
            &env.current_contract_address(),
            &escrow.seller,
            &milestone.amount,
        );
    }

    /// Raise a dispute - buyer or seller
    pub fn raise_dispute(env: Env, escrow_id: u64, reason: String, caller: Address) {
        let mut escrow: EscrowDetails = env
            .storage()
            .persistent()
            .get(&DataKey::Escrow(escrow_id))
            .expect("Escrow not found");

        if caller != escrow.buyer && caller != escrow.seller {
            panic!("Only buyer or seller can raise dispute");
        }
        caller.require_auth();

        if escrow.status != EscrowStatus::Active {
            panic!("Can only dispute active escrows");
        }

        escrow.status = EscrowStatus::Disputed;
        escrow.dispute_reason = reason;
        escrow.dispute_raised_by = Some(caller);

        env.storage().persistent().set(&DataKey::Escrow(escrow_id), &escrow);
    }

    /// Resolve dispute by admin (Todo: change admin structure to DAO/multisig in production)
    pub fn resolve_dispute(
        env: Env,
        escrow_id: u64,
        release_to_seller: i128,
        refund_to_buyer: i128,
    ) {
        assert_only_admin(&env);

        let mut escrow: EscrowDetails = env
            .storage()
            .persistent()
            .get(&DataKey::Escrow(escrow_id))
            .expect("Escrow not found");

        if escrow.status != EscrowStatus::Disputed {
            panic!("Escrow is not in dispute");
        }

        let remaining = escrow
            .total_amount
            .checked_sub(escrow.released_amount)
            .expect("Arithmetic error");

        if release_to_seller < 0 || refund_to_buyer < 0 {
            panic!("Non-negative amounts required");
        }
        let total_distribution = release_to_seller
            .checked_add(refund_to_buyer)
            .expect("Distribution overflow");
        if total_distribution != remaining {
            panic!("Distribution must equal remaining funds");
        }

        escrow.status = EscrowStatus::Completed;
        escrow.released_amount = escrow.total_amount;
        env.storage().persistent().set(&DataKey::Escrow(escrow_id), &escrow);

        let token_client = token::Client::new(&env, &escrow.token);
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
    }

    /// Full refund to buyer (seller or admin)
    pub fn refund(env: Env, escrow_id: u64, caller: Address) {
        let mut escrow: EscrowDetails = env
            .storage()
            .persistent()
            .get(&DataKey::Escrow(escrow_id))
            .expect("Escrow not found");

        let admin = get_admin(&env);
        if caller != escrow.seller && caller != admin {
            panic!("Only seller or admin can initiate refund");
        }
        caller.require_auth();

        if escrow.status != EscrowStatus::Active {
            panic!("Can only refund active escrows");
        }
        if escrow.released_amount > 0 {
            panic!("Cannot refund after milestone release");
        }

        escrow.status = EscrowStatus::Refunded;
        env.storage().persistent().set(&DataKey::Escrow(escrow_id), &escrow);

        let token_client = token::Client::new(&env, &escrow.token);
        token_client.transfer(
            &env.current_contract_address(),
            &escrow.buyer,
            &escrow.total_amount,
        );
    }

    // Buyer sets a unix timestamp after which remaining funds can auto-release if no dispute
    pub fn set_auto_release_time(env: Env, escrow_id: u64, when_unix_secs: u64) {
        // Auth: buyer only
        let mut escrow: EscrowDetails = env
            .storage()
            .persistent()
            .get(&DataKey::Escrow(escrow_id))
            .expect("Escrow not found");
        escrow.buyer.require_auth();

        if escrow.status != EscrowStatus::Active {
            panic!("Only active escrows");
        }
        escrow.auto_release_time = Some(when_unix_secs);
        env.storage().persistent().set(&DataKey::Escrow(escrow_id), &escrow);
    }

    // Anyone can trigger if buyer is unavailable or offline
    pub fn try_auto_release(env: Env, escrow_id: u64) {
        let mut escrow: EscrowDetails = env
            .storage()
            .persistent()
            .get(&DataKey::Escrow(escrow_id))
            .expect("Escrow not found");

        if escrow.status != EscrowStatus::Active {
            panic!("Not active");
        }
        if escrow.dispute_raised_by.is_some() {
            panic!("Disputed");
        }
        let Some(deadline) = escrow.auto_release_time else {
            panic!("No auto-release set");
        };

        // Safe read of ledger time
        let now = env.ledger().timestamp();
        if now < deadline {
            panic!("Too early");
        }

        // Complete escrow & mark all pending milestones as released
        let remaining = escrow.total_amount
            .checked_sub(escrow.released_amount)
            .expect("math");
        for i in 0..escrow.milestones.len() {
            let mut m = escrow.milestones.get(i).unwrap();
            if m.status == MilestoneStatus::Pending {
                m.status = MilestoneStatus::Released;
                escrow.milestones.set(i, m.clone());
            }
        }
        escrow.released_amount = escrow.total_amount;
        escrow.status = EscrowStatus::Completed;
        env.storage().persistent().set(&DataKey::Escrow(escrow_id), &escrow);

        if remaining > 0 {
            let token_client = token::Client::new(&env, &escrow.token);
            token_client.transfer(
                &env.current_contract_address(),
                &escrow.seller,
                &remaining,
            );
        }
    }

    /// Admin function to emergency cancel an escrow
    /// Refunds *remaining* funds to buyer; already-released funds to seller are untouched.
    pub fn emergency_cancel(env: Env, escrow_id: u64) {
        assert_only_admin(&env);

        let mut escrow: EscrowDetails = env
            .storage()
            .persistent()
            .get(&DataKey::Escrow(escrow_id))
            .expect("Escrow not found");

        if escrow.status != EscrowStatus::Active && escrow.status != EscrowStatus::Disputed {
            panic!("Only active or disputed escrows can be cancelled");
        }

        let remaining = escrow
            .total_amount
            .checked_sub(escrow.released_amount)
            .expect("math");

        escrow.status = EscrowStatus::Cancelled;
        env.storage().persistent().set(&DataKey::Escrow(escrow_id), &escrow);

        if remaining > 0 {
            let token_client = token::Client::new(&env, &escrow.token);
            token_client.transfer(
                &env.current_contract_address(),
                &escrow.buyer,
                &remaining,
            );
        }
    }

    /// Get escrow details
    pub fn get_escrow(env: Env, escrow_id: u64) -> EscrowDetails {
        env.storage()
            .persistent()
            .get(&DataKey::Escrow(escrow_id))
            .expect("Escrow not found")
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
