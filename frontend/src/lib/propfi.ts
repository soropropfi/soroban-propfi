import {
  createPropFi,
  type PropFiSDK,
  type PropFiConfig,
  type PropertyData,
  type FractionInfo,
  type Attestation,
  type HealthFactor,
  type ProposalData,
  type JurisdictionRules,
  type RiskParams,
  PropertyStatus,
  LoanStatus,
} from "@propfi/sdk"

export type {
  PropFiSDK,
  PropFiConfig,
  PropertyData,
  FractionInfo,
  Attestation,
  HealthFactor,
  ProposalData,
  JurisdictionRules,
  RiskParams,
}
export { PropertyStatus, LoanStatus }

const DEFAULT_RPC_URL =
  process.env.NEXT_PUBLIC_STELLAR_RPC_URL || "https://soroban-testnet.stellar.org"
const DEFAULT_NETWORK_PASSPHRASE =
  process.env.NEXT_PUBLIC_STELLAR_NETWORK_PASSPHRASE ||
  "Test SDF Network ; September 2015"

let cachedSdk: PropFiSDK | null | undefined

export function createPropFiSDK(config: PropFiConfig): PropFiSDK {
  return createPropFi(config)
}

export function getConfiguredPropFiSDK(): PropFiSDK | null {
  if (cachedSdk !== undefined) return cachedSdk

  const complianceRegistryId = process.env.NEXT_PUBLIC_COMPLIANCE_REGISTRY_ID
  const propertyRegistryId = process.env.NEXT_PUBLIC_PROPERTY_REGISTRY_ID
  const fractionVaultId = process.env.NEXT_PUBLIC_FRACTION_VAULT_ID
  const mortgagePoolId = process.env.NEXT_PUBLIC_MORTGAGE_POOL_ID

  if (
    !complianceRegistryId ||
    !propertyRegistryId ||
    !fractionVaultId ||
    !mortgagePoolId
  ) {
    cachedSdk = null
    return null
  }

  cachedSdk = createPropFi({
    rpcUrl: DEFAULT_RPC_URL,
    networkPassphrase: DEFAULT_NETWORK_PASSPHRASE,
    complianceRegistryId,
    propertyRegistryId,
    fractionVaultId,
    mortgagePoolId,
    oracleAdapterId: process.env.NEXT_PUBLIC_ORACLE_ADAPTER_ID,
    rentDistributorId: process.env.NEXT_PUBLIC_RENT_DISTRIBUTOR_ID,
    paymentBridgeId: process.env.NEXT_PUBLIC_PAYMENT_BRIDGE_ID,
    governanceId: process.env.NEXT_PUBLIC_GOVERNANCE_ID,
  })

  return cachedSdk
}

export interface FreighterSigner {
  getPublicKey(): Promise<string>
  signTransaction(txXdr: string): Promise<string>
}

function getFreighter() {
  if (typeof window === "undefined" || !window.freighter) {
    throw new Error("Freighter wallet not available")
  }
  return window.freighter
}

export function createFreighterSigner(): FreighterSigner {
  return {
    async getPublicKey(): Promise<string> {
      const f = getFreighter()
      const { publicKey } = await f.getPublicKey()
      return publicKey
    },
    async signTransaction(txXdr: string): Promise<string> {
      const f = getFreighter()
      const { signedTxXdr } = await f.signTransaction(txXdr, {
        networkPassphrase: DEFAULT_NETWORK_PASSPHRASE,
      })
      return signedTxXdr
    },
  }
}

export async function isFreighterAvailable(): Promise<boolean> {
  if (typeof window === "undefined") return false
  try {
    if (!window.freighter) return false
    const { isConnected } = await window.freighter.isConnected()
    return isConnected
  } catch {
    return false
  }
}

declare global {
  interface Window {
    freighter?: {
      getPublicKey(): Promise<{ publicKey: string }>
      signTransaction(
        txXdr: string,
        opts?: { networkPassphrase?: string }
      ): Promise<{ signedTxXdr: string }>
      isConnected(): Promise<{ isConnected: boolean }>
    }
  }
}
