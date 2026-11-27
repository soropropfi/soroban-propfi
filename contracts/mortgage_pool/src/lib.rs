#![no_std]
//! Permissionless on-chain lending against tokenized property equity. LTV-gated with automated liquidation at 80% threshold.
use propfi_types::{HealthFactor, LoanData, LoanStatus, PropertyData, PropertyStatus};
use soroban_sdk::{contract, contractimpl, contracttype, Address, Env, IntoVal, Symbol, Vec};

#[derive(Clone)]
#[contracttype]
pub enum DataKey {
    Admin,
    Loan(u64), // loan_id -> LoanData
    LoanCounter,
    Liquidity(Address), // LP address -> balance
    TotalLiquidity,
    LiquidityToken,
    PropertyRegistry,
    OracleAdapter,
    ActivePropertyLoan(u64), // prop_id -> active loan_id
    AccruedInterest(u64),    // loan_id -> unpaid carried-over interest
    MaxLtvBps,
    LiquidationThresholdBps,
    InterestRateBps,
}

const MAX_LTV_BPS: u32 = 7000; // 70%
const LIQUIDATION_THRESHOLD_BPS: u32 = 8000; // 80%
const INTEREST_RATE_BPS: u32 = 500; // 5% annual
const SECONDS_PER_YEAR: u64 = 31_536_000;

#[contract]
pub struct MortgagePool;

#[contractimpl]
impl MortgagePool {
    /// Sets admin, token, property registry, and oracle. Called once at deployment.
    pub fn initialize(
        env: Env,
        admin: Address,
        token: Address,
        property_reg: Address,
        oracle: Address,
    ) {
        let existing: Option<Address> = env.storage().instance().get(&DataKey::Admin);
        if existing.is_some() {
            panic!("already initialized");
        }
        env.storage().instance().set(&DataKey::Admin, &admin);
        env.storage()
            .instance()
            .set(&DataKey::LiquidityToken, &token);
        env.storage()
            .instance()
            .set(&DataKey::PropertyRegistry, &property_reg);
        env.storage()
            .instance()
            .set(&DataKey::OracleAdapter, &oracle);
        env.storage().instance().set(&DataKey::LoanCounter, &0u64);
        env.storage()
            .instance()
            .set(&DataKey::TotalLiquidity, &0i128);
        env.storage()
            .instance()
            .set(&DataKey::MaxLtvBps, &MAX_LTV_BPS);
        env.storage().instance().set(
            &DataKey::LiquidationThresholdBps,
            &LIQUIDATION_THRESHOLD_BPS,
        );
        env.storage()
            .instance()
            .set(&DataKey::InterestRateBps, &INTEREST_RATE_BPS);
    }

    /// Updates protocol risk parameters (max LTV, liquidation threshold, annual interest rate in bps). Admin-only.
    pub fn set_risk_params(
        env: Env,
        max_ltv_bps: u32,
        liquidation_threshold_bps: u32,
        interest_rate_bps: u32,
    ) {
        let admin: Address = env.storage().instance().get(&DataKey::Admin).unwrap();
        admin.require_auth();

        if max_ltv_bps == 0 {
            panic!("max LTV must be positive");
        }
        if max_ltv_bps >= liquidation_threshold_bps {
            panic!("max LTV must be below liquidation threshold");
        }
        if liquidation_threshold_bps > 10000 {
            panic!("liquidation threshold cannot exceed 10000 bps");
        }
        if interest_rate_bps > 5000 {
            panic!("interest rate cannot exceed 5000 bps");
        }

        env.storage()
            .instance()
            .set(&DataKey::MaxLtvBps, &max_ltv_bps);
        env.storage().instance().set(
            &DataKey::LiquidationThresholdBps,
            &liquidation_threshold_bps,
        );
        env.storage()
            .instance()
            .set(&DataKey::InterestRateBps, &interest_rate_bps);

        env.events().publish(
            (Symbol::new(&env, "RiskParamsUpdated"),),
            (max_ltv_bps, liquidation_threshold_bps, interest_rate_bps),
        );
    }

    /// Opens a new loan against a property. Borrower must authorize. Enforces active status, no concurrent loan, and max LTV.
    pub fn open_loan(env: Env, borrower: Address, prop_id: u64, amount: i128) -> u64 {
        borrower.require_auth();
        if amount <= 0 {
            panic!("amount must be positive");
        }

        let property_reg: Address = env
            .storage()
            .instance()
            .get(&DataKey::PropertyRegistry)
            .unwrap();
        let property: PropertyData = env.invoke_contract(
            &property_reg,
            &Symbol::new(&env, "get_property"),
            Vec::from_array(&env, [prop_id.into_val(&env)]),
        );

        if property.owner != borrower {
            panic!("only property owner can open loan");
        }
        if property.status != PropertyStatus::Active {
            panic!("property is not active");
        }
        if env
            .storage()
            .instance()
            .has(&DataKey::ActivePropertyLoan(prop_id))
        {
            panic!("property already has an active loan");
        }

        let max_ltv_bps: u32 = env
            .storage()
            .instance()
            .get(&DataKey::MaxLtvBps)
            .unwrap_or(MAX_LTV_BPS);
        let interest_rate_bps: u32 = env
            .storage()
            .instance()
            .get(&DataKey::InterestRateBps)
            .unwrap_or(INTEREST_RATE_BPS);

        let valuation = property.valuation;
        let max_loan = valuation * (max_ltv_bps as i128) / 10000;
        if amount > max_loan {
            panic!("loan amount exceeds max LTV");
        }

        let total_liq: i128 = env
            .storage()
            .instance()
            .get(&DataKey::TotalLiquidity)
            .unwrap_or(0);
        if amount > total_liq {
            panic!("insufficient pool liquidity");
        }

        let mut counter: u64 = env.storage().instance().get(&DataKey::LoanCounter).unwrap();
        counter += 1;
        env.storage()
            .instance()
            .set(&DataKey::LoanCounter, &counter);

        let now = env.ledger().timestamp();
        let loan = LoanData {
            prop_id,
            borrower: borrower.clone(),
            amount,
            collateral_valuation: valuation,
            ltv_bps: (amount * 10000 / valuation) as u32,
            interest_rate_bps,
            created_at: now,
            last_repayment_at: now,
            status: LoanStatus::Active,
        };

        env.storage().instance().set(&DataKey::Loan(counter), &loan);
        env.storage()
            .instance()
            .set(&DataKey::ActivePropertyLoan(prop_id), &counter);
        env.storage()
            .instance()
            .set(&DataKey::TotalLiquidity, &(total_liq - amount));

        let token: Address = env
            .storage()
            .instance()
            .get(&DataKey::LiquidityToken)
            .unwrap();
        let vault = env.current_contract_address();
        env.invoke_contract::<()>(
            &token,
            &Symbol::new(&env, "transfer"),
            Vec::from_array(
                &env,
                [vault.to_val(), borrower.to_val(), amount.into_val(&env)],
            ),
        );

        env.events().publish(
            (Symbol::new(&env, "LoanOpened"), counter),
            (borrower, prop_id, amount),
        );

        counter
    }

    /// Repays `amount` of a loan. Only callable by the borrower.
    pub fn repay(env: Env, borrower: Address, loan_id: u64, amount: i128) {
        borrower.require_auth();
        if amount <= 0 {
            panic!("amount must be positive");
        }
        let mut loan: LoanData = env
            .storage()
            .instance()
            .get(&DataKey::Loan(loan_id))
            .unwrap_or_else(|| panic!("loan not found"));
        if loan.borrower != borrower {
            panic!("only loan borrower can repay");
        }
        if loan.status != LoanStatus::Active {
            panic!("loan is not active");
        }

        let total_interest = MortgagePool::calculate_interest_internal(env.clone(), loan_id, &loan);
        let total_due = loan.amount + total_interest;

        let repayment = if amount > total_due {
            total_due
        } else {
            amount
        };

        let token: Address = env
            .storage()
            .instance()
            .get(&DataKey::LiquidityToken)
            .unwrap();
        let vault = env.current_contract_address();
        env.invoke_contract::<()>(
            &token,
            &Symbol::new(&env, "transfer"),
            Vec::from_array(
                &env,
                [borrower.to_val(), vault.to_val(), repayment.into_val(&env)],
            ),
        );

        if repayment >= total_due {
            loan.amount = 0;
            loan.status = LoanStatus::Repaid;
            env.storage()
                .instance()
                .remove(&DataKey::AccruedInterest(loan_id));
            env.storage()
                .instance()
                .remove(&DataKey::ActivePropertyLoan(loan.prop_id));
        } else {
            if repayment >= total_interest {
                loan.amount -= repayment - total_interest;
                env.storage()
                    .instance()
                    .remove(&DataKey::AccruedInterest(loan_id));
            } else {
                let unpaid_interest = total_interest - repayment;
                env.storage()
                    .instance()
                    .set(&DataKey::AccruedInterest(loan_id), &unpaid_interest);
            }
            loan.last_repayment_at = env.ledger().timestamp();
        }

        env.storage().instance().set(&DataKey::Loan(loan_id), &loan);

        let total_liq: i128 = env
            .storage()
            .instance()
            .get(&DataKey::TotalLiquidity)
            .unwrap_or(0);
        env.storage()
            .instance()
            .set(&DataKey::TotalLiquidity, &(total_liq + repayment));

        env.events().publish(
            (Symbol::new(&env, "Repaid"), loan_id),
            (borrower, repayment),
        );
    }

    /// Liquidates an underwater loan (LTV > 80%). Callable by anyone.
    pub fn liquidate(env: Env, liquidator: Address, loan_id: u64) {
        liquidator.require_auth();
        let mut loan: LoanData = env
            .storage()
            .instance()
            .get(&DataKey::Loan(loan_id))
            .unwrap_or_else(|| panic!("loan not found"));
        if loan.status != LoanStatus::Active {
            panic!("loan is not active");
        }

        let health = MortgagePool::loan_health(env.clone(), loan_id);
        if health.is_healthy {
            panic!("loan is healthy, cannot liquidate");
        }

        loan.status = LoanStatus::Liquidated;
        env.storage().instance().set(&DataKey::Loan(loan_id), &loan);
        env.storage()
            .instance()
            .remove(&DataKey::AccruedInterest(loan_id));
        env.storage()
            .instance()
            .remove(&DataKey::ActivePropertyLoan(loan.prop_id));

        env.events()
            .publish((Symbol::new(&env, "Liquidated"), loan_id), liquidator);
    }

    /// Deposits tokens to the liquidity pool. Callable by any LP.
    pub fn deposit_liquidity(env: Env, lp: Address, amount: i128) {
        lp.require_auth();
        if amount <= 0 {
            panic!("amount must be positive");
        }

        let token: Address = env
            .storage()
            .instance()
            .get(&DataKey::LiquidityToken)
            .unwrap();
        let vault = env.current_contract_address();
        env.invoke_contract::<()>(
            &token,
            &Symbol::new(&env, "transfer"),
            Vec::from_array(&env, [lp.to_val(), vault.to_val(), amount.into_val(&env)]),
        );

        let key = DataKey::Liquidity(lp.clone());
        let balance: i128 = env.storage().instance().get(&key).unwrap_or(0);
        env.storage().instance().set(&key, &(balance + amount));

        let total_liq: i128 = env
            .storage()
            .instance()
            .get(&DataKey::TotalLiquidity)
            .unwrap_or(0);
        env.storage()
            .instance()
            .set(&DataKey::TotalLiquidity, &(total_liq + amount));

        env.events()
            .publish((Symbol::new(&env, "LiquidityDeposited"),), (lp, amount));
    }

    /// Withdraws tokens from the liquidity pool. Callable by the LP.
    pub fn withdraw_liquidity(env: Env, lp: Address, amount: i128) {
        lp.require_auth();
        if amount <= 0 {
            panic!("amount must be positive");
        }

        let key = DataKey::Liquidity(lp.clone());
        let balance: i128 = env.storage().instance().get(&key).unwrap_or(0);
        if balance < amount {
            panic!("insufficient LP balance");
        }

        let total_liq: i128 = env
            .storage()
            .instance()
            .get(&DataKey::TotalLiquidity)
            .unwrap_or(0);
        if total_liq < amount {
            panic!("insufficient pool liquidity");
        }

        env.storage().instance().set(&key, &(balance - amount));
        env.storage()
            .instance()
            .set(&DataKey::TotalLiquidity, &(total_liq - amount));

        let token: Address = env
            .storage()
            .instance()
            .get(&DataKey::LiquidityToken)
            .unwrap();
        let vault = env.current_contract_address();
        env.invoke_contract::<()>(
            &token,
            &Symbol::new(&env, "transfer"),
            Vec::from_array(&env, [vault.to_val(), lp.to_val(), amount.into_val(&env)]),
        );

        env.events()
            .publish((Symbol::new(&env, "LiquidityWithdrawn"),), (lp, amount));
    }

    /// Returns the LoanData for a given loan ID.
    pub fn get_loan(env: Env, loan_id: u64) -> LoanData {
        env.storage()
            .instance()
            .get(&DataKey::Loan(loan_id))
            .unwrap_or_else(|| panic!("loan not found"))
    }

    /// Returns the liquidity balance of an LP in the pool.
    pub fn get_lp_balance(env: Env, lp: Address) -> i128 {
        env.storage()
            .instance()
            .get(&DataKey::Liquidity(lp))
            .unwrap_or(0)
    }

    /// Returns the total available liquidity in the pool.
    pub fn get_total_liquidity(env: Env) -> i128 {
        env.storage()
            .instance()
            .get(&DataKey::TotalLiquidity)
            .unwrap_or(0)
    }

    /// Returns the current risk parameters: (max_ltv_bps, liquidation_threshold_bps, interest_rate_bps).
    pub fn get_risk_params(env: Env) -> (u32, u32, u32) {
        let max_ltv = env
            .storage()
            .instance()
            .get(&DataKey::MaxLtvBps)
            .unwrap_or(MAX_LTV_BPS);
        let liq_threshold = env
            .storage()
            .instance()
            .get(&DataKey::LiquidationThresholdBps)
            .unwrap_or(LIQUIDATION_THRESHOLD_BPS);
        let interest_rate = env
            .storage()
            .instance()
            .get(&DataKey::InterestRateBps)
            .unwrap_or(INTEREST_RATE_BPS);
        (max_ltv, liq_threshold, interest_rate)
    }

    /// Returns the total number of loans opened.
    pub fn loan_count(env: Env) -> u64 {
        env.storage()
            .instance()
            .get(&DataKey::LoanCounter)
            .unwrap_or(0)
    }

    /// Returns the active loan ID for a property, if one exists.
    pub fn get_active_loan_for_property(env: Env, prop_id: u64) -> Option<u64> {
        env.storage()
            .instance()
            .get(&DataKey::ActivePropertyLoan(prop_id))
    }

    /// Returns the HealthFactor for a loan, indicating whether it's at risk of liquidation.
    pub fn loan_health(env: Env, loan_id: u64) -> HealthFactor {
        let loan: LoanData = env
            .storage()
            .instance()
            .get(&DataKey::Loan(loan_id))
            .unwrap_or_else(|| panic!("loan not found"));

        let property_reg: Address = env
            .storage()
            .instance()
            .get(&DataKey::PropertyRegistry)
            .unwrap();
        let property: PropertyData = env.invoke_contract(
            &property_reg,
            &Symbol::new(&env, "get_property"),
            Vec::from_array(&env, [loan.prop_id.into_val(&env)]),
        );

        let liq_threshold_bps: u32 = env
            .storage()
            .instance()
            .get(&DataKey::LiquidationThresholdBps)
            .unwrap_or(LIQUIDATION_THRESHOLD_BPS);

        let interest = MortgagePool::calculate_interest_internal(env.clone(), loan_id, &loan);
        let current_debt = loan.amount + interest;
        let current_ltv = (current_debt * 10000 / property.valuation) as u32;

        HealthFactor {
            ratio: current_ltv,
            is_healthy: current_ltv < liq_threshold_bps,
        }
    }

    fn calculate_interest_internal(env: Env, loan_id: u64, loan: &LoanData) -> i128 {
        let carried: i128 = env
            .storage()
            .instance()
            .get(&DataKey::AccruedInterest(loan_id))
            .unwrap_or(0);
        let elapsed = env.ledger().timestamp() - loan.last_repayment_at;
        let newly_accrued = if elapsed == 0 {
            0
        } else {
            (loan.amount * (loan.interest_rate_bps as i128) * (elapsed as i128))
                / (10000 * (SECONDS_PER_YEAR as i128))
        };

        carried + newly_accrued
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use propfi_oracle_adapter::{OracleAdapter, OracleAdapterClient};
    use propfi_property_registry::{PropertyRegistry, PropertyRegistryClient};
    use soroban_sdk::testutils::{Address as _, Ledger};
    use soroban_sdk::{symbol_short, BytesN, Env};

    fn setup() -> (
        Env,
        Address,
        Address,
        MortgagePoolClient<'static>,
        Address,
        Address,
        Address,
    ) {
        let env = Env::default();
        env.mock_all_auths();
        let admin = Address::generate(&env);
        let property_owner = Address::generate(&env);

        let token = env
            .register_stellar_asset_contract_v2(admin.clone())
            .address();

        let prop_reg_id = env.register_contract(None, PropertyRegistry);
        let prop_reg_client = PropertyRegistryClient::new(&env, &prop_reg_id);
        prop_reg_client.initialize(&admin);

        let doc_hash = BytesN::from_array(&env, &[0u8; 32]);
        let _prop_id = prop_reg_client.register_property(
            &property_owner,
            &100_000i128,
            &doc_hash,
            &symbol_short!("US"),
        );

        let oracle_id = env.register_contract(None, OracleAdapter);
        let oracle_client = OracleAdapterClient::new(&env, &oracle_id);
        oracle_client.initialize(&admin, &86400u64);
        oracle_client.add_oracle(&admin, &100u32);
        oracle_client.submit_price(&admin, &Symbol::new(&env, "PROP_USD"), &100_000i128);

        let pool_id = env.register_contract(None, MortgagePool);
        let pool_client = MortgagePoolClient::new(&env, &pool_id);
        pool_client.initialize(&admin, &token, &prop_reg_id, &oracle_id);

        (
            env,
            admin,
            property_owner,
            pool_client,
            token,
            prop_reg_id,
            oracle_id,
        )
    }

    #[test]
    fn test_deposit_and_open_loan() {
        let (env, admin, owner, pool, token, _, _) = setup();
        let sac = soroban_sdk::token::StellarAssetClient::new(&env, &token);

        sac.mint(&admin, &100_000i128);
        pool.deposit_liquidity(&admin, &50_000i128);

        let loan_id = pool.open_loan(&owner, &1u64, &30_000i128);
        assert_eq!(loan_id, 1);
        let token_client = soroban_sdk::token::TokenClient::new(&env, &token);
        assert_eq!(token_client.balance(&owner), 30_000);
    }

    #[test]
    #[should_panic(expected = "loan amount exceeds max LTV")]
    fn test_ltv_enforcement() {
        let (env, admin, owner, pool, token, _, _) = setup();
        let sac = soroban_sdk::token::StellarAssetClient::new(&env, &token);
        sac.mint(&admin, &100_000i128);
        pool.deposit_liquidity(&admin, &100_000i128);

        pool.open_loan(&owner, &1u64, &80_000i128);
    }

    #[test]
    fn test_repay_loan() {
        let (env, admin, owner, pool, token, _, _) = setup();
        let sac = soroban_sdk::token::StellarAssetClient::new(&env, &token);
        sac.mint(&admin, &100_000i128);
        pool.deposit_liquidity(&admin, &50_000i128);

        let loan_id = pool.open_loan(&owner, &1u64, &20_000i128);

        env.ledger()
            .set_timestamp(env.ledger().timestamp() + SECONDS_PER_YEAR);

        sac.mint(&owner, &1_000i128);
        pool.repay(&owner, &loan_id, &21_000i128);

        let token_client = soroban_sdk::token::TokenClient::new(&env, &token);
        assert_eq!(token_client.balance(&owner), 0);
    }

    #[test]
    fn test_liquidation_health() {
        let (env, admin, owner, pool, token, prop_reg_id, oracle_id) = setup();
        let sac = soroban_sdk::token::StellarAssetClient::new(&env, &token);
        sac.mint(&admin, &100_000i128);
        pool.deposit_liquidity(&admin, &100_000i128);

        let loan_id = pool.open_loan(&owner, &1u64, &60_000i128);

        let oracle_client = OracleAdapterClient::new(&env, &oracle_id);
        oracle_client.submit_price(&admin, &Symbol::new(&env, "PROP_USD"), &70_000i128);

        let prop_reg_client = PropertyRegistryClient::new(&env, &prop_reg_id);
        prop_reg_client.update_valuation(
            &1u64,
            &70_000i128,
            &oracle_id,
            &Symbol::new(&env, "PROP_USD"),
        );

        let health = pool.loan_health(&loan_id);
        assert!(!health.is_healthy);
        assert!(health.ratio > 8000);

        pool.liquidate(&admin, &loan_id);
        let loan = pool.get_loan(&loan_id);
        assert_eq!(loan.status, LoanStatus::Liquidated);
    }

    #[test]
    fn test_liquidity_queries_and_withdrawal() {
        let (env, admin, _owner, pool, token, _, _) = setup();
        let sac = soroban_sdk::token::StellarAssetClient::new(&env, &token);
        sac.mint(&admin, &100_000i128);

        pool.deposit_liquidity(&admin, &60_000i128);
        assert_eq!(pool.get_lp_balance(&admin), 60_000);
        assert_eq!(pool.get_total_liquidity(), 60_000);

        pool.withdraw_liquidity(&admin, &20_000i128);
        assert_eq!(pool.get_lp_balance(&admin), 40_000);
        assert_eq!(pool.get_total_liquidity(), 40_000);
    }

    #[test]
    #[should_panic(expected = "only loan borrower can repay")]
    fn test_repay_by_non_borrower_panics() {
        let (env, admin, owner, pool, token, _, _) = setup();
        let sac = soroban_sdk::token::StellarAssetClient::new(&env, &token);
        sac.mint(&admin, &100_000i128);
        pool.deposit_liquidity(&admin, &50_000i128);

        let loan_id = pool.open_loan(&owner, &1u64, &20_000i128);
        let stranger = Address::generate(&env);
        sac.mint(&stranger, &20_000i128);
        pool.repay(&stranger, &loan_id, &10_000i128);
    }

    #[test]
    #[should_panic(expected = "property already has an active loan")]
    fn test_double_collateralization_panics() {
        let (env, admin, owner, pool, token, _, _) = setup();
        let sac = soroban_sdk::token::StellarAssetClient::new(&env, &token);
        sac.mint(&admin, &100_000i128);
        pool.deposit_liquidity(&admin, &100_000i128);

        pool.open_loan(&owner, &1u64, &30_000i128);
        pool.open_loan(&owner, &1u64, &20_000i128);
    }

    #[test]
    fn test_reborrow_after_repayment_succeeds() {
        let (env, admin, owner, pool, token, _, _) = setup();
        let sac = soroban_sdk::token::StellarAssetClient::new(&env, &token);
        sac.mint(&admin, &100_000i128);
        pool.deposit_liquidity(&admin, &100_000i128);

        let loan_id = pool.open_loan(&owner, &1u64, &30_000i128);
        assert_eq!(pool.get_active_loan_for_property(&1u64), Some(loan_id));
        assert_eq!(pool.loan_count(), 1);

        pool.repay(&owner, &loan_id, &30_000i128);
        assert_eq!(pool.get_active_loan_for_property(&1u64), None);

        let second_loan_id = pool.open_loan(&owner, &1u64, &25_000i128);
        assert_eq!(second_loan_id, 2);
        assert_eq!(pool.loan_count(), 2);
        assert_eq!(
            pool.get_active_loan_for_property(&1u64),
            Some(second_loan_id)
        );
    }

    #[test]
    #[should_panic(expected = "property is not active")]
    fn test_inactive_property_loan_panics() {
        let (env, admin, owner, pool, token, prop_reg_id, _) = setup();
        let sac = soroban_sdk::token::StellarAssetClient::new(&env, &token);
        sac.mint(&admin, &100_000i128);
        pool.deposit_liquidity(&admin, &100_000i128);

        let prop_reg_client = PropertyRegistryClient::new(&env, &prop_reg_id);
        prop_reg_client.set_status(&1u64, &PropertyStatus::UnderMaintenance);

        pool.open_loan(&owner, &1u64, &20_000i128);
    }

    #[test]
    fn test_partial_repayment_preserves_unpaid_interest() {
        let (env, admin, owner, pool, token, _, _) = setup();
        let sac = soroban_sdk::token::StellarAssetClient::new(&env, &token);
        sac.mint(&admin, &100_000i128);
        pool.deposit_liquidity(&admin, &100_000i128);

        // 50,000 @ 5% APR -> 2,500 interest after 1 year
        let loan_id = pool.open_loan(&owner, &1u64, &50_000i128);
        env.ledger()
            .set_timestamp(env.ledger().timestamp() + SECONDS_PER_YEAR);

        // Partial repayment of 1,000 leaves 1,500 unpaid interest + 50,000 principal = 51,500 total debt
        pool.repay(&owner, &loan_id, &1_000i128);
        let loan_mid = pool.get_loan(&loan_id);
        assert_eq!(loan_mid.status, LoanStatus::Active);
        assert_eq!(loan_mid.amount, 50_000);

        let health = pool.loan_health(&loan_id);
        assert_eq!(health.ratio, 5150); // 51,500 / 100,000 = 51.5%

        // Repay remaining 51,500 to close the loan
        sac.mint(&owner, &2_500i128);
        pool.repay(&owner, &loan_id, &51_500i128);
        let loan_final = pool.get_loan(&loan_id);
        assert_eq!(loan_final.status, LoanStatus::Repaid);
        assert_eq!(loan_final.amount, 0);
        assert_eq!(pool.get_active_loan_for_property(&1u64), None);
    }

    #[test]
    fn test_set_risk_params_and_views() {
        let (_env, _admin, _owner, pool, _, _, _) = setup();
        assert_eq!(pool.get_risk_params(), (7000, 8000, 500));

        pool.set_risk_params(&6500u32, &7500u32, &600u32);
        assert_eq!(pool.get_risk_params(), (6500, 7500, 600));
    }

    #[test]
    #[should_panic(expected = "max LTV must be below liquidation threshold")]
    fn test_invalid_risk_params_panics() {
        let (_env, _admin, _owner, pool, _, _, _) = setup();
        pool.set_risk_params(&8000u32, &8000u32, &500u32);
    }
}
