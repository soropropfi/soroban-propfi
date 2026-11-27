import { nativeToScVal } from '@stellar/stellar-sdk';
import { SorobanClient, type SorobanSigner } from './base';
import type { HealthFactor, LoanData, RiskParams, TxOptions } from '../types';

export class MortgagePoolClient extends SorobanClient {
  constructor(rpcUrl: string, contractId: string, networkPassphrase?: string) {
    super(rpcUrl, contractId, networkPassphrase);
  }

  async initialize(
    admin: string,
    token: string,
    propertyReg: string,
    oracle: string,
    signer: SorobanSigner,
    options?: TxOptions,
  ): Promise<string> {
    return this.signAndSend(
      'initialize',
      [
        nativeToScVal(admin, { type: 'address' }),
        nativeToScVal(token, { type: 'address' }),
        nativeToScVal(propertyReg, { type: 'address' }),
        nativeToScVal(oracle, { type: 'address' }),
      ],
      signer,
      options,
    );
  }

  async openLoan(
    borrower: string,
    propId: number,
    amount: bigint,
    signer: SorobanSigner,
    options?: TxOptions,
  ): Promise<string> {
    return this.signAndSend(
      'open_loan',
      [
        nativeToScVal(borrower, { type: 'address' }),
        nativeToScVal(propId, { type: 'u64' }),
        nativeToScVal(amount, { type: 'i128' }),
      ],
      signer,
      options,
    );
  }

  async repay(
    borrower: string,
    loanId: number,
    amount: bigint,
    signer: SorobanSigner,
    options?: TxOptions,
  ): Promise<string> {
    return this.signAndSend(
      'repay',
      [
        nativeToScVal(borrower, { type: 'address' }),
        nativeToScVal(loanId, { type: 'u64' }),
        nativeToScVal(amount, { type: 'i128' }),
      ],
      signer,
      options,
    );
  }

  async liquidate(
    liquidator: string,
    loanId: number,
    signer: SorobanSigner,
    options?: TxOptions,
  ): Promise<string> {
    return this.signAndSend(
      'liquidate',
      [
        nativeToScVal(liquidator, { type: 'address' }),
        nativeToScVal(loanId, { type: 'u64' }),
      ],
      signer,
      options,
    );
  }

  async depositLiquidity(
    lp: string,
    amount: bigint,
    signer: SorobanSigner,
    options?: TxOptions,
  ): Promise<string> {
    return this.signAndSend(
      'deposit_liquidity',
      [
        nativeToScVal(lp, { type: 'address' }),
        nativeToScVal(amount, { type: 'i128' }),
      ],
      signer,
      options,
    );
  }

  async withdrawLiquidity(
    lp: string,
    amount: bigint,
    signer: SorobanSigner,
    options?: TxOptions,
  ): Promise<string> {
    return this.signAndSend(
      'withdraw_liquidity',
      [
        nativeToScVal(lp, { type: 'address' }),
        nativeToScVal(amount, { type: 'i128' }),
      ],
      signer,
      options,
    );
  }

  async loanHealth(loanId: number): Promise<HealthFactor> {
    const result = await this.simulateView('loan_health', [
      nativeToScVal(loanId, { type: 'u64' }),
    ]);
    return result as HealthFactor;
  }

  async getLoan(loanId: number): Promise<LoanData> {
    const result = await this.simulateView('get_loan', [
      nativeToScVal(loanId, { type: 'u64' }),
    ]);
    return result as LoanData;
  }

  async getLpBalance(lp: string): Promise<bigint> {
    const result = await this.simulateView('get_lp_balance', [
      nativeToScVal(lp, { type: 'address' }),
    ]);
    return BigInt(result as number);
  }

  async getTotalLiquidity(): Promise<bigint> {
    const result = await this.simulateView('get_total_liquidity', []);
    return BigInt(result as number);
  }

  async setRiskParams(
    maxLtvBps: number,
    liquidationThresholdBps: number,
    interestRateBps: number,
    signer: SorobanSigner,
    options?: TxOptions,
  ): Promise<string> {
    return this.signAndSend(
      'set_risk_params',
      [
        nativeToScVal(maxLtvBps, { type: 'u32' }),
        nativeToScVal(liquidationThresholdBps, { type: 'u32' }),
        nativeToScVal(interestRateBps, { type: 'u32' }),
      ],
      signer,
      options,
    );
  }

  async getRiskParams(): Promise<RiskParams> {
    const result = await this.simulateView('get_risk_params', []);
    const tuple = result as Array<number | bigint>;
    return {
      max_ltv_bps: Number(tuple[0]),
      liquidation_threshold_bps: Number(tuple[1]),
      interest_rate_bps: Number(tuple[2]),
    };
  }

  async loanCount(): Promise<number> {
    const result = await this.simulateView('loan_count', []);
    return Number(result);
  }

  async getActiveLoanForProperty(propId: number): Promise<number | null> {
    const result = await this.simulateView('get_active_loan_for_property', [
      nativeToScVal(propId, { type: 'u64' }),
    ]);
    return result === null || result === undefined ? null : Number(result);
  }
}
