import {
  Account,
  Contract,
  SorobanRpc,
  TransactionBuilder,
  Networks,
  nativeToScVal,
  scValToNative,
  xdr,
  Transaction,
} from '@stellar/stellar-sdk';
import { Buffer } from 'buffer';
import type { TxOptions } from '../types';

export interface SorobanSigner {
  signTransaction(txXdr: string): Promise<string>;
  getPublicKey(): Promise<string>;
}

export function toBytesBuffer(val: string | Uint8Array): Buffer {
  if (typeof Buffer !== 'undefined' && Buffer.isBuffer(val)) {
    return val;
  }
  if (val instanceof Uint8Array) {
    return Buffer.from(val);
  }
  if (typeof val === 'string') {
    if (val.startsWith('0x')) {
      return Buffer.from(val.slice(2), 'hex');
    }
    if (/^[0-9a-fA-F]+$/.test(val) && val.length % 2 === 0) {
      return Buffer.from(val, 'hex');
    }
    return Buffer.from(val, 'utf-8');
  }
  return Buffer.from(String(val));
}

export class SorobanClient {
  protected server: SorobanRpc.Server;
  protected contract: Contract;
  protected networkPassphrase: string;
  private static readonly DUMMY_ADDRESS = 'GAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAWHF';

  constructor(rpcUrl: string, contractId: string, networkPassphrase?: string) {
    this.server = new SorobanRpc.Server(rpcUrl);
    this.contract = new Contract(contractId);
    this.networkPassphrase = networkPassphrase ?? Networks.PUBLIC;
  }

  async simulateView(method: string, params: xdr.ScVal[]): Promise<any> {
    const tx = new TransactionBuilder(
      new Account(SorobanClient.DUMMY_ADDRESS, '0'),
      {
        fee: '100',
        networkPassphrase: this.networkPassphrase,
      },
    )
      .addOperation(this.contract.call(method, ...params))
      .setTimeout(30)
      .build();

    const result = await this.server.simulateTransaction(tx);

    if (SorobanRpc.Api.isSimulationError(result)) {
      throw new Error(`Simulation error: ${result.error}`);
    }

    if (!result.result) {
      throw new Error('No result from simulation');
    }

    return scValToNative(result.result.retval);
  }

  async prepareTransaction(
    method: string,
    params: xdr.ScVal[],
    source: string,
    options?: TxOptions,
  ): Promise<Transaction> {
    const account = await this.server.getAccount(source);
    const tx = new TransactionBuilder(account, {
      fee: String(options?.fee ?? '100'),
      networkPassphrase: this.networkPassphrase,
    })
      .addOperation(this.contract.call(method, ...params))
      .setTimeout(options?.timeoutInSeconds ?? 30)
      .build();

    return this.server.prepareTransaction(tx);
  }

  async signAndSend(
    method: string,
    params: xdr.ScVal[],
    signer: SorobanSigner,
    options?: TxOptions,
  ): Promise<string> {
    const source = await signer.getPublicKey();
    const prepared = await this.prepareTransaction(method, params, source, options);
    const txXdr = prepared.toXDR();
    const signedXdr = await signer.signTransaction(txXdr);
    const signedTx = TransactionBuilder.fromXDR(signedXdr, this.networkPassphrase) as Transaction;
    const resp = await this.server.sendTransaction(signedTx);

    if (resp.status === 'ERROR') {
      throw new Error(`Transaction error: ${resp.errorResult ? resp.errorResult.toXDR('base64') : 'unknown'}`);
    }

    return resp.hash;
  }

  async getTransactionStatus(hash: string): Promise<SorobanRpc.Api.GetTransactionResponse> {
    return this.server.getTransaction(hash);
  }
}
