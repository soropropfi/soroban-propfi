"use client"

import {
  createContext,
  useContext,
  useState,
  useEffect,
  useCallback,
  type ReactNode,
} from "react"
import { Button } from "@/components/ui/button"
import { isFreighterAvailable, createFreighterSigner } from "@/lib/propfi"

export interface WalletState {
  address: string
  connected: boolean
}

interface WalletContextValue {
  wallet: WalletState
  loading: boolean
  error: string | null
  connect: () => Promise<void>
  disconnect: () => void
}

const WalletContext = createContext<WalletContextValue | null>(null)

export function WalletProvider({ children }: { children: ReactNode }) {
  const [wallet, setWallet] = useState<WalletState>({ address: "", connected: false })
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const connect = useCallback(async () => {
    setLoading(true)
    setError(null)
    try {
      const available = await isFreighterAvailable()
      if (!available) {
        throw new Error("Freighter wallet not found. Please install the Freighter extension.")
      }
      const signer = createFreighterSigner()
      const publicKey = await signer.getPublicKey()
      setWallet({ address: publicKey, connected: true })
    } catch (err) {
      const message = err instanceof Error ? err.message : "Wallet connection failed"
      setError(message)
      console.error("Wallet connection failed:", err)
    } finally {
      setLoading(false)
    }
  }, [])

  const disconnect = useCallback(() => {
    setWallet({ address: "", connected: false })
    setError(null)
  }, [])

  return (
    <WalletContext.Provider value={{ wallet, loading, error, connect, disconnect }}>
      {children}
    </WalletContext.Provider>
  )
}

export function useWallet(): WalletContextValue {
  const ctx = useContext(WalletContext)
  if (!ctx) {
    throw new Error("useWallet must be used within a WalletProvider")
  }
  return ctx
}

interface WalletConnectProps {
  wallet: WalletState
  loading: boolean
  error?: string | null
  onConnect: () => void
  onDisconnect: () => void
}

export function WalletConnect({
  wallet,
  loading,
  error,
  onConnect,
  onDisconnect,
}: WalletConnectProps) {
  const [mounted, setMounted] = useState(false)

  useEffect(() => {
    setMounted(true)
  }, [])

  if (!mounted) return null

  if (wallet.connected) {
    return (
      <div className="flex items-center gap-3">
        <div className="flex items-center gap-2">
          <div className="h-2 w-2 rounded-full bg-green-500" />
          <span className="text-sm text-muted-foreground hidden sm:inline">
            {wallet.address.slice(0, 4)}...{wallet.address.slice(-4)}
          </span>
        </div>
        <Button variant="outline" size="sm" onClick={onDisconnect}>
          Disconnect
        </Button>
      </div>
    )
  }

  return (
    <div className="flex items-center gap-2">
      {error && (
        <span className="text-xs text-destructive hidden lg:inline max-w-[220px] truncate" title={error}>
          {error}
        </span>
      )}
      <Button size="sm" onClick={onConnect} disabled={loading}>
        {loading ? "Connecting..." : "Connect Wallet"}
      </Button>
    </div>
  )
}
