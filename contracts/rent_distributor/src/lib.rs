#![no_std]
//! Pro-rata rent distribution engine. Deposits are tracked per property and distributed to fraction holders based on their balance.
use soroban_sdk::{contract, contractimpl, contracttype, Address, Env, IntoVal, Symbol, Vec};

#[derive(Clone)]
#[contracttype]
pub enum DataKey {
    Admin,
    AccumulatedYield(u64),       // prop_id -> i128 (scaled by 1e12)
    UserLastYield(Address, u64), // (user, prop_id) -> i128 (scaled)
    UserPending(Address, u64),   // (user, prop_id) -> i128
    Schedule(u64),               // prop_id -> u32 (days)
    RentToken(u64),              // prop_id -> Address
    FractionVault,
    LastDistributed(u64), // prop_id -> u64 (timestamp)
    TotalDeposited(u64),  // prop_id -> i128
}

const SCALING_FACTOR: i128 = 1_000_000_000_000; // 1e12
const SECONDS_PER_DAY: u64 = 86_400;

#[contract]
pub struct RentDistributor;

#[contractimpl]
impl RentDistributor {
    /// Sets the admin address. Called once at deployment.
    pub fn initialize(env: Env, admin: Address) {
        let existing: Option<Address> = env.storage().instance().get(&DataKey::Admin);
        if existing.is_some() {
            panic!("already initialized");
        }
        env.storage().instance().set(&DataKey::Admin, &admin);
    }

    /// Deposits `amount` of `token` as rent for a property. Caller must authorize and transfer tokens.
    pub fn deposit_rent(env: Env, sender: Address, prop_id: u64, amount: i128, token: Address) {
        sender.require_auth();
        if amount <= 0 {
            panic!("amount must be positive");
        }

        if let Some(existing_token) = env
            .storage()
            .instance()
            .get::<DataKey, Address>(&DataKey::RentToken(prop_id))
        {
            if existing_token != token {
                panic!("rent token mismatch");
            }
        }

        let vault = env.current_contract_address();
        env.invoke_contract::<()>(
            &token,
            &Symbol::new(&env, "transfer"),
            Vec::from_array(
                &env,
                [sender.to_val(), vault.to_val(), amount.into_val(&env)],
            ),
        );

        let fraction_vault: Address = env
            .storage()
            .instance()
            .get(&DataKey::FractionVault)
            .unwrap();
        let info: (u128, i128, Address, Address, Address) = env.invoke_contract(
            &fraction_vault,
            &Symbol::new(&env, "get_fraction_info"),
            Vec::from_array(&env, [prop_id.into_val(&env)]),
        );
        let total_supply = info.0;

        if total_supply == 0 {
            panic!("no fractions issued for property");
        }

        let yield_per_share = amount
            .checked_mul(SCALING_FACTOR)
            .unwrap()
            .checked_div(total_supply as i128)
            .unwrap();

        let current_acc: i128 = env
            .storage()
            .instance()
            .get(&DataKey::AccumulatedYield(prop_id))
            .unwrap_or(0);
        env.storage().instance().set(
            &DataKey::AccumulatedYield(prop_id),
            &(current_acc + yield_per_share),
        );

        env.storage()
            .instance()
            .set(&DataKey::RentToken(prop_id), &token);

        let total_deposited: i128 = env
            .storage()
            .instance()
            .get(&DataKey::TotalDeposited(prop_id))
            .unwrap_or(0);
        env.storage().instance().set(
            &DataKey::TotalDeposited(prop_id),
            &total_deposited.checked_add(amount).unwrap(),
        );

        env.events().publish(
            (Symbol::new(&env, "RentDeposited"), prop_id),
            (sender, amount, token),
        );
    }

    /// Triggers yield distribution for a property, enforcing any configured schedule interval. Emits a YieldDistributed event.
    pub fn distribute(env: Env, prop_id: u64) {
        let now = env.ledger().timestamp();
        let interval_days: u32 = env
            .storage()
            .instance()
            .get(&DataKey::Schedule(prop_id))
            .unwrap_or(0);

        if interval_days > 0 {
            let last: u64 = env
                .storage()
                .instance()
                .get(&DataKey::LastDistributed(prop_id))
                .unwrap_or(0);
            if last > 0 {
                let min_next = last + (interval_days as u64) * SECONDS_PER_DAY;
                if now < min_next {
                    panic!("distribution interval not elapsed");
                }
            }
        }

        env.storage()
            .instance()
            .set(&DataKey::LastDistributed(prop_id), &now);

        env.events()
            .publish((Symbol::new(&env, "YieldDistributed"), prop_id), now);
    }

    /// Claims all pending yield for an investor on a property. Transfers tokens to the investor.
    pub fn claim(env: Env, prop_id: u64, investor: Address) {
        investor.require_auth();

        let pending = RentDistributor::pending_yield(env.clone(), investor.clone(), prop_id);
        if pending <= 0 {
            panic!("no yield to claim");
        }

        let token: Address = env
            .storage()
            .instance()
            .get(&DataKey::RentToken(prop_id))
            .unwrap_or_else(|| panic!("no rent token set"));

        let current_acc: i128 = env
            .storage()
            .instance()
            .get(&DataKey::AccumulatedYield(prop_id))
            .unwrap_or(0);
        env.storage().instance().set(
            &DataKey::UserLastYield(investor.clone(), prop_id),
            &current_acc,
        );
        env.storage()
            .instance()
            .set(&DataKey::UserPending(investor.clone(), prop_id), &0i128);

        let vault = env.current_contract_address();
        env.invoke_contract::<()>(
            &token,
            &Symbol::new(&env, "transfer"),
            Vec::from_array(
                &env,
                [vault.to_val(), investor.to_val(), pending.into_val(&env)],
            ),
        );

        env.events().publish(
            (Symbol::new(&env, "YieldClaimed"), prop_id),
            (investor, pending, token),
        );
    }

    /// Returns the pending (unclaimed) yield for an investor on a property.
    pub fn pending_yield(env: Env, investor: Address, prop_id: u64) -> i128 {
        let fraction_vault: Address = env
            .storage()
            .instance()
            .get(&DataKey::FractionVault)
            .unwrap();
        let balance: u128 = env.invoke_contract(
            &fraction_vault,
            &Symbol::new(&env, "get_balance"),
            Vec::from_array(&env, [investor.to_val(), prop_id.into_val(&env)]),
        );

        RentDistributor::pending_yield_internal(&env, investor, prop_id, balance)
    }

    /// Sets the distribution interval in days for a property. Admin-only.
    pub fn set_schedule(env: Env, prop_id: u64, interval_days: u32) {
        let admin: Address = env.storage().instance().get(&DataKey::Admin).unwrap();
        admin.require_auth();

        if interval_days == 0 {
            panic!("interval must be positive");
        }

        env.storage()
            .instance()
            .set(&DataKey::Schedule(prop_id), &interval_days);
    }

    /// Returns the distribution interval in days for a property (0 if unset).
    pub fn get_schedule(env: Env, prop_id: u64) -> u32 {
        env.storage()
            .instance()
            .get(&DataKey::Schedule(prop_id))
            .unwrap_or(0)
    }

    /// Returns the rent token configured for a property, if any.
    pub fn get_rent_token(env: Env, prop_id: u64) -> Option<Address> {
        env.storage().instance().get(&DataKey::RentToken(prop_id))
    }

    /// Returns the cumulative rent deposited for a property.
    pub fn get_total_deposited(env: Env, prop_id: u64) -> i128 {
        env.storage()
            .instance()
            .get(&DataKey::TotalDeposited(prop_id))
            .unwrap_or(0)
    }

    /// Returns the timestamp of the last distribution for a property (0 if never distributed).
    pub fn get_last_distributed(env: Env, prop_id: u64) -> u64 {
        env.storage()
            .instance()
            .get(&DataKey::LastDistributed(prop_id))
            .unwrap_or(0)
    }

    /// Sets the FractionVault contract address for balance queries. Admin-only.
    pub fn set_fraction_vault(env: Env, vault: Address) {
        let admin: Address = env.storage().instance().get(&DataKey::Admin).unwrap();
        admin.require_auth();
        env.storage()
            .instance()
            .set(&DataKey::FractionVault, &vault);
    }

    /// Called by FractionVault when a user's balance changes. Records the yield snapshot.
    pub fn checkpoint(env: Env, caller: Address, investor: Address, prop_id: u64, balance: u128) {
        caller.require_auth();
        let fraction_vault: Address = env
            .storage()
            .instance()
            .get(&DataKey::FractionVault)
            .unwrap();
        if caller != fraction_vault {
            panic!("unauthorized checkpoint");
        }

        let pending =
            RentDistributor::pending_yield_internal(&env, investor.clone(), prop_id, balance);
        let current_acc: i128 = env
            .storage()
            .instance()
            .get(&DataKey::AccumulatedYield(prop_id))
            .unwrap_or(0);

        env.storage()
            .instance()
            .set(&DataKey::UserPending(investor.clone(), prop_id), &pending);
        env.storage().instance().set(
            &DataKey::UserLastYield(investor.clone(), prop_id),
            &current_acc,
        );
    }

    fn pending_yield_internal(env: &Env, investor: Address, prop_id: u64, balance: u128) -> i128 {
        let current_acc: i128 = env
            .storage()
            .instance()
            .get(&DataKey::AccumulatedYield(prop_id))
            .unwrap_or(0);
        let user_last_acc: i128 = env
            .storage()
            .instance()
            .get(&DataKey::UserLastYield(investor.clone(), prop_id))
            .unwrap_or(0);
        let user_pending: i128 = env
            .storage()
            .instance()
            .get(&DataKey::UserPending(investor.clone(), prop_id))
            .unwrap_or(0);

        let diff = current_acc - user_last_acc;
        if diff <= 0 {
            return user_pending;
        }

        let new_yield = (balance as i128)
            .checked_mul(diff)
            .unwrap()
            .checked_div(SCALING_FACTOR)
            .unwrap();

        user_pending + new_yield
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use propfi_compliance_registry::{ComplianceRegistry, ComplianceRegistryClient};
    use propfi_fraction_vault::{FractionVault, FractionVaultClient};
    use propfi_property_registry::{PropertyRegistry, PropertyRegistryClient};
    use soroban_sdk::testutils::{Address as _, Ledger};
    use soroban_sdk::{symbol_short, BytesN, Env};

    fn setup() -> (
        Env,
        Address,
        Address,
        RentDistributorClient<'static>,
        Address,
        Address,
    ) {
        let env = Env::default();
        env.mock_all_auths();
        let admin = Address::generate(&env);
        let property_owner = Address::generate(&env);

        let compliance_id = env.register_contract(None, ComplianceRegistry);
        let compliance_client = ComplianceRegistryClient::new(&env, &compliance_id);
        compliance_client.initialize(&admin);

        let prop_reg_id = env.register_contract(None, PropertyRegistry);
        let prop_reg_client = PropertyRegistryClient::new(&env, &prop_reg_id);
        prop_reg_client.initialize(&admin);

        let doc_hash = BytesN::from_array(&env, &[0u8; 32]);
        let prop_id = prop_reg_client.register_property(
            &property_owner,
            &100_000i128,
            &doc_hash,
            &symbol_short!("US"),
        );

        let vault_id = env.register_contract(None, FractionVault);
        let vault_client = FractionVaultClient::new(&env, &vault_id);
        vault_client.initialize(&admin);

        let token = env
            .register_stellar_asset_contract_v2(admin.clone())
            .address();
        vault_client.fractionalize(
            &prop_id,
            &1000u128,
            &100i128,
            &token,
            &prop_reg_id,
            &compliance_id,
        );

        let distributor_id = env.register_contract(None, RentDistributor);
        let distributor_client = RentDistributorClient::new(&env, &distributor_id);
        distributor_client.initialize(&admin);
        distributor_client.set_fraction_vault(&vault_id);

        vault_client.set_rent_distributor(&distributor_id);

        (
            env,
            admin,
            property_owner,
            distributor_client,
            token,
            vault_id,
        )
    }

    #[test]
    fn test_single_deposit_and_claim() {
        let (env, admin, _owner, distributor, token, vault_id) = setup();
        let investor = Address::generate(&env);
        let prop_id = 1u64;

        let vault_client = FractionVaultClient::new(&env, &vault_id);
        let info = vault_client.get_fraction_info(&prop_id);
        let compliance_id = info.4;
        let compliance_client = ComplianceRegistryClient::new(&env, &compliance_id);
        compliance_client.attest(
            &investor,
            &soroban_sdk::Bytes::from_slice(&env, b"p"),
            &symbol_short!("US"),
            &365,
        );

        let sac = soroban_sdk::token::StellarAssetClient::new(&env, &token);
        sac.mint(&investor, &100_000i128);
        vault_client.buy_fraction(&investor, &prop_id, &100u128);

        sac.mint(&admin, &10_000i128);
        distributor.deposit_rent(&admin, &prop_id, &10_000i128, &token);

        assert_eq!(distributor.pending_yield(&investor, &prop_id), 1_000);

        distributor.claim(&prop_id, &investor);
        let token_client = soroban_sdk::token::TokenClient::new(&env, &token);
        assert_eq!(token_client.balance(&investor), 91_000);
    }

    #[test]
    fn test_multiple_deposits() {
        let (env, admin, _owner, distributor, token, vault_id) = setup();
        let investor = Address::generate(&env);
        let prop_id = 1u64;

        let vault_client = FractionVaultClient::new(&env, &vault_id);
        let info = vault_client.get_fraction_info(&prop_id);
        let compliance_id = info.4;
        ComplianceRegistryClient::new(&env, &compliance_id).attest(
            &investor,
            &soroban_sdk::Bytes::from_slice(&env, b"p"),
            &symbol_short!("US"),
            &365,
        );

        let sac = soroban_sdk::token::StellarAssetClient::new(&env, &token);
        sac.mint(&investor, &100_000i128);
        vault_client.buy_fraction(&investor, &prop_id, &500u128);

        sac.mint(&admin, &20_000i128);
        distributor.deposit_rent(&admin, &prop_id, &10_000i128, &token);
        assert_eq!(distributor.pending_yield(&investor, &prop_id), 5_000);

        distributor.deposit_rent(&admin, &prop_id, &10_000i128, &token);
        assert_eq!(distributor.pending_yield(&investor, &prop_id), 10_000);

        distributor.claim(&prop_id, &investor);
        assert_eq!(distributor.pending_yield(&investor, &prop_id), 0);
    }

    #[test]
    fn test_checkpointing_on_balance_change() {
        let (env, admin, _owner, distributor, token, vault_id) = setup();
        let investor = Address::generate(&env);
        let prop_id = 1u64;

        let vault_client = FractionVaultClient::new(&env, &vault_id);
        let info = vault_client.get_fraction_info(&prop_id);
        let compliance_id = info.4;
        ComplianceRegistryClient::new(&env, &compliance_id).attest(
            &investor,
            &soroban_sdk::Bytes::from_slice(&env, b"p"),
            &symbol_short!("US"),
            &365,
        );

        let sac = soroban_sdk::token::StellarAssetClient::new(&env, &token);
        sac.mint(&investor, &200_000i128);

        vault_client.buy_fraction(&investor, &prop_id, &100u128);

        sac.mint(&admin, &20_000i128);
        distributor.deposit_rent(&admin, &prop_id, &10_000i128, &token);
        assert_eq!(distributor.pending_yield(&investor, &prop_id), 1_000);

        vault_client.buy_fraction(&investor, &prop_id, &400u128);
        assert_eq!(distributor.pending_yield(&investor, &prop_id), 1_000);

        distributor.deposit_rent(&admin, &prop_id, &10_000i128, &token);
        assert_eq!(distributor.pending_yield(&investor, &prop_id), 6_000);

        distributor.claim(&prop_id, &investor);
        assert_eq!(distributor.pending_yield(&investor, &prop_id), 0);
    }

    #[test]
    #[should_panic(expected = "rent token mismatch")]
    fn test_deposit_rent_token_mismatch_panics() {
        let (env, admin, _owner, distributor, token, _vault_id) = setup();
        let prop_id = 1u64;
        let other_token = env
            .register_stellar_asset_contract_v2(admin.clone())
            .address();

        let sac1 = soroban_sdk::token::StellarAssetClient::new(&env, &token);
        sac1.mint(&admin, &10_000i128);
        distributor.deposit_rent(&admin, &prop_id, &5_000i128, &token);

        let sac2 = soroban_sdk::token::StellarAssetClient::new(&env, &other_token);
        sac2.mint(&admin, &10_000i128);
        distributor.deposit_rent(&admin, &prop_id, &5_000i128, &other_token);
    }

    #[test]
    #[should_panic(expected = "distribution interval not elapsed")]
    fn test_distribute_enforces_schedule_interval() {
        let (env, _admin, _owner, distributor, _token, _vault_id) = setup();
        let prop_id = 1u64;

        distributor.set_schedule(&prop_id, &30u32);
        env.ledger().set_timestamp(env.ledger().timestamp() + 100);
        distributor.distribute(&prop_id);

        // Immediate second distribute before 30 days elapse must panic
        distributor.distribute(&prop_id);
    }

    #[test]
    fn test_distribute_succeeds_after_schedule_interval() {
        let (env, _admin, _owner, distributor, _token, _vault_id) = setup();
        let prop_id = 1u64;

        distributor.set_schedule(&prop_id, &30u32);
        env.ledger().set_timestamp(1_000_000);
        distributor.distribute(&prop_id);
        assert_eq!(distributor.get_last_distributed(&prop_id), 1_000_000);

        env.ledger().set_timestamp(1_000_000 + 30 * SECONDS_PER_DAY);
        distributor.distribute(&prop_id);
        assert_eq!(
            distributor.get_last_distributed(&prop_id),
            1_000_000 + 30 * SECONDS_PER_DAY
        );
    }

    #[test]
    #[should_panic(expected = "interval must be positive")]
    fn test_zero_schedule_panics() {
        let (_env, _admin, _owner, distributor, _token, _vault_id) = setup();
        distributor.set_schedule(&1u64, &0u32);
    }

    #[test]
    fn test_rent_distributor_views() {
        let (env, admin, _owner, distributor, token, _vault_id) = setup();
        let prop_id = 1u64;

        assert_eq!(distributor.get_schedule(&prop_id), 0);
        assert_eq!(distributor.get_rent_token(&prop_id), None);
        assert_eq!(distributor.get_total_deposited(&prop_id), 0);
        assert_eq!(distributor.get_last_distributed(&prop_id), 0);

        distributor.set_schedule(&prop_id, &14u32);
        assert_eq!(distributor.get_schedule(&prop_id), 14);

        let sac = soroban_sdk::token::StellarAssetClient::new(&env, &token);
        sac.mint(&admin, &15_000i128);
        distributor.deposit_rent(&admin, &prop_id, &10_000i128, &token);
        distributor.deposit_rent(&admin, &prop_id, &5_000i128, &token);

        assert_eq!(distributor.get_rent_token(&prop_id), Some(token));
        assert_eq!(distributor.get_total_deposited(&prop_id), 15_000);
    }
}
