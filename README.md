# Soroban E-commerce Escrow (Milestone Payments)

A simple, test-driven Soroban smart contract for buyer–seller escrows with milestone-based releases, disputes, refunds, and auto-release by deadline.

The goal is to keep the code and usage easy to understand while following safe on-chain patterns (auth checks, CEI, stable error codes).

## What this contract does

- Create escrow between a buyer and a seller, denominated in a token.
- Split total into milestones (each with amount + description).
- Buyer releases milestones one by one; contract sends funds to the seller.
- Dispute handling (buyer or seller can open; admin resolves with any split).
- Refunds (seller or admin can fully refund buyer if nothing was released).
- Auto-release after a buyer-set deadline (if no dispute).
- Emergency cancel by admin (refunds remaining funds to buyer).

## Project layout

```
contracts/hello-world/
├─ src/
│ ├─ lib.rs # contract code
│ └─ test.rs # comprehensive unit tests
├─ Cargo.toml
└─ README.md # this file
```

## Quick start

### Prereqs

- Rust & Cargo (stable)
- Soroban Rust SDK
  & Stellar CLI (for building, deploying, invoking contracts)

### Build & test

```bash
# from contracts/hello-world
cargo contract build
cargo test
```

The tests mint tokens, create escrows, release milestones, raise/resolve disputes, refund, and check balances & state transitions.

### Typical flows (at a glance)

#### Happy path (single milestone)

1. Admin initializes contract.

2. Buyer creates escrow (funds move to contract).

3. Buyer releases milestone.

4. Seller receives funds, escrow completes.

#### Dispute path

1. Buyer creates escrow.

2. Delivery issue → Buyer or Seller raises dispute.

3. Admin calls resolve_dispute(id, release_to_seller, refund_to_buyer) where the sum equals remaining funds.

#### Refund path

1. Buyer creates escrow.

2. Nothing released yet → Seller (or Admin) calls refund; buyer gets full amount back.

#### Auto-release path

1. Buyer sets auto_release_time.

2. After deadline (and if no dispute), anyone can call try_auto_release; remaining funds go to seller.

### Admin & setup

- `initialize(env, admin) -> ()`
  Sets the contract admin. Admin must auth. Only once.

- `update_admin(env, new_admin) -> ()`
  Only admin can update admin.

### Core escrow

- `create_escrow(env, buyer, seller, token, milestone_amounts, milestone_descriptions) -> u64`
  Buyer must auth. Transfers the sum of milestone amounts from buyer to the contract. Returns `escrow_id.`

- `release_milestone(env, escrow_id, milestone_index) -> ()`
  Buyer must auth. Sends the milestone amount from the contract to the seller. Marks milestone as released; completes escrow when all milestones are released.

- `get_escrow(env, escrow_id) -> EscrowDetails`
  Returns full details (buyer, seller, token, totals, milestones, status, dispute fields).

- `get_escrow_count(env) -> u64`
  Number of escrows created so far.

### Disputes & refunds

- `raise_dispute(env, escrow_id, reason, caller) -> ()`
  Buyer or seller must auth. Only when escrow is Active.

- `resolve_dispute(env, escrow_id, release_to_seller, refund_to_buyer) -> ()`
  Only admin. Must equal remaining funds (unreleased portion). Transfers accordingly and completes the escrow.

- `refund(env, escrow_id, caller) -> ()`
  Seller or admin must auth. Full refund to buyer only if nothing was released and escrow is Active.

### Timed release & emergency

- `set_auto_release_time(env, escrow_id, when_unix_secs) -> ()`
  Buyer must auth. Sets a deadline for auto-release.

- `try_auto_release(env, escrow_id) -> ()`
  Anyone can call. If deadline passed and no dispute, releases all remaining funds to seller and completes.

- `emergency_cancel(env, escrow_id) -> ()`
  Only admin. Refunds remaining funds to buyer and marks escrow as Cancelled. Allowed for Active or Disputed escrows.

### Why error numbers?

You'll see:

```
#[repr(u32)]
#[contracterror]
pub enum EscrowError {
  AlreadyInitialized = 1,
  // ...
  CannotCancelCompleted = 22,
}
```

Soroban turns contract errors into on-chain numeric codes. Assigning explicit, stable numbers keeps your ABI stable across upgrades—clients and explorers can rely on a code's meaning even if you reorder the enum in Rust later.

Tip: Some teams reserve ranges (e.g., 1xx init/admin, 2xx validation, 3xx milestones, 4xx disputes, …) to keep things organized and future-proof.

### Safety patterns we use

- Auth checks first (e.g., buyer/seller/admin).

- Validate inputs (non-empty, positive amounts, matched arrays).

- Checked arithmetic (checked_add, checked_sub) to avoid overflows.

- CEI pattern (Check-Effects-Interactions): We update storage first, then call token transfer to avoid re-entrancy style issues.

### Running/reading the tests

The tests live in `src/test.rs` and cover:

1. Initialization and double-init protection

2. Creating escrows (single & multiple milestones)

3. Input validation (mismatched arrays, empty milestones, negative amounts)

4. Releasing milestones (sequential, duplicate release protection)

5. Raising disputes (buyer/seller vs third party)

6. Resolving disputes (full refund, split, invalid splits)

7. Refund rules (seller/admin only, not after release)

8. Auto-release after deadline

9. Emergency cancel

10. Multiple independent escrows

Just run:

```
cargo test
```

If a test fails, the panic message will include the numeric error code (from EscrowError) and event log entries that help you locate the failing branch.

### Notes & troubleshooting

- Tests use `env.mock_all_auths()` to bypass signature requirements while still exercising `require_auth()` paths.

- Token contracts are set up per test via `register_stellar_asset_contract_v2` and minted to buyers.

- If you change the error enum, keep numeric codes stable (don't reuse or reshuffle).
