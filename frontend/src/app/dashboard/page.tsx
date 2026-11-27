"use client"

import { useState, useEffect } from "react"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { useWallet } from "@/components/WalletConnect"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { getConfiguredPropFiSDK, createFreighterSigner } from "@/lib/propfi"

interface HoldingRow {
  propId: number
  balance: bigint
  pendingYield: bigint
}

interface PortfolioSummary {
  totalProperties: number
  totalFractions: bigint
  pendingYield: bigint
  activeLoans: number
}

export default function DashboardPage() {
  const { wallet } = useWallet()
  const [summary, setSummary] = useState<PortfolioSummary>({
    totalProperties: 0,
    totalFractions: BigInt(0),
    pendingYield: BigInt(0),
    activeLoans: 0,
  })
  const [holdings, setHoldings] = useState<HoldingRow[]>([])
  const [loading, setLoading] = useState(false)
  const [claimMessage, setClaimMessage] = useState<string | null>(null)
  const [isLive, setIsLive] = useState(false)
  const [mounted, setMounted] = useState(false)

  useEffect(() => {
    setMounted(true)
  }, [])

  useEffect(() => {
    const sdk = getConfiguredPropFiSDK()
    setIsLive(Boolean(sdk))
    if (!sdk || !wallet.connected || !wallet.address) return

    setLoading(true)
    ;(async () => {
      try {
        const count = await sdk.propertyRegistry.propertyCount()
        const rows: HoldingRow[] = []
        let totalFractions = BigInt(0)
        let totalYield = BigInt(0)
        let activeLoans = 0

        for (let propId = 1; propId <= count; propId++) {
          const bal = await sdk.fractionVault.getBalance(wallet.address, propId)
          let yieldAmt = BigInt(0)
          if (sdk.rentDistributor) {
            try {
              yieldAmt = await sdk.rentDistributor.pendingYield(wallet.address, propId)
            } catch {
              yieldAmt = BigInt(0)
            }
          }
          try {
            const loanId = await sdk.mortgagePool.getActiveLoanForProperty(propId)
            if (loanId !== null) {
              const loan = await sdk.mortgagePool.getLoan(loanId)
              if (loan.borrower === wallet.address) {
                activeLoans += 1
              }
            }
          } catch {
            // ignore if property has no active loan
          }

          if (bal > BigInt(0) || yieldAmt > BigInt(0)) {
            rows.push({ propId, balance: bal, pendingYield: yieldAmt })
            totalFractions += bal
            totalYield += yieldAmt
          }
        }

        setHoldings(rows)
        setSummary({
          totalProperties: rows.length,
          totalFractions,
          pendingYield: totalYield,
          activeLoans,
        })
      } catch (err) {
        console.error("Failed to load dashboard data:", err)
      } finally {
        setLoading(false)
      }
    })()
  }, [wallet.connected, wallet.address])

  if (!mounted) return null

  const handleClaim = async (propId: number) => {
    const sdk = getConfiguredPropFiSDK()
    if (!sdk?.rentDistributor || !wallet.connected) return
    try {
      setClaimMessage(`Claiming yield for Property #${propId}...`)
      const signer = createFreighterSigner()
      const hash = await sdk.rentDistributor.claim(propId, wallet.address, signer)
      setClaimMessage(`Yield claimed! Tx: ${hash.slice(0, 12)}...`)
    } catch (err) {
      setClaimMessage(err instanceof Error ? err.message : "Claim failed")
    }
  }

  return (
    <div className="space-y-8">
      <div className="flex items-start justify-between gap-4">
        <div>
          <h1 className="text-3xl font-bold">Dashboard</h1>
          <p className="text-muted-foreground mt-1">
            {wallet.connected
              ? `Connected as ${wallet.address.slice(0, 6)}...${wallet.address.slice(-4)}`
              : "Connect your wallet to view your portfolio"}
          </p>
        </div>
        <Badge variant={isLive ? "success" : "secondary"}>
          {isLive ? "Live Network" : "Preview Mode"}
        </Badge>
      </div>

      <div className="grid gap-4 md:grid-cols-2 lg:grid-cols-4">
        <Card>
          <CardHeader className="flex flex-row items-center justify-between space-y-0 pb-2">
            <CardTitle className="text-sm font-medium">Properties</CardTitle>
          </CardHeader>
          <CardContent>
            <div className="text-2xl font-bold">{summary.totalProperties}</div>
            <p className="text-xs text-muted-foreground">Owned & invested</p>
          </CardContent>
        </Card>
        <Card>
          <CardHeader className="flex flex-row items-center justify-between space-y-0 pb-2">
            <CardTitle className="text-sm font-medium">Fractions</CardTitle>
          </CardHeader>
          <CardContent>
            <div className="text-2xl font-bold">{summary.totalFractions.toString()}</div>
            <p className="text-xs text-muted-foreground">Total fraction balance</p>
          </CardContent>
        </Card>
        <Card>
          <CardHeader className="flex flex-row items-center justify-between space-y-0 pb-2">
            <CardTitle className="text-sm font-medium">Pending Yield</CardTitle>
          </CardHeader>
          <CardContent>
            <div className="text-2xl font-bold">{summary.pendingYield.toString()}</div>
            <p className="text-xs text-muted-foreground">Unclaimed rent yield</p>
          </CardContent>
        </Card>
        <Card>
          <CardHeader className="flex flex-row items-center justify-between space-y-0 pb-2">
            <CardTitle className="text-sm font-medium">Active Loans</CardTitle>
          </CardHeader>
          <CardContent>
            <div className="text-2xl font-bold">{summary.activeLoans}</div>
            <p className="text-xs text-muted-foreground">Outstanding mortgages</p>
          </CardContent>
        </Card>
      </div>

      {claimMessage && (
        <p className="text-sm text-muted-foreground">{claimMessage}</p>
      )}

      <Tabs defaultValue="investments" className="space-y-4">
        <TabsList>
          <TabsTrigger value="investments">My Investments</TabsTrigger>
          <TabsTrigger value="yield">Yield History</TabsTrigger>
          <TabsTrigger value="loans">Loans</TabsTrigger>
        </TabsList>

        <TabsContent value="investments" className="space-y-4">
          <Card>
            <CardHeader>
              <CardTitle>Investments</CardTitle>
            </CardHeader>
            <CardContent>
              {!wallet.connected ? (
                <p className="text-sm text-muted-foreground">
                  Connect your wallet to view your investments.
                </p>
              ) : loading ? (
                <p className="text-sm text-muted-foreground">
                  Loading portfolio from Soroban...
                </p>
              ) : holdings.length === 0 ? (
                <p className="text-sm text-muted-foreground">
                  No investments yet. Browse properties to get started.
                </p>
              ) : (
                <div className="space-y-3">
                  {holdings.map((row) => (
                    <div
                      key={row.propId}
                      className="flex items-center justify-between border-b pb-3 last:border-b-0 last:pb-0"
                    >
                      <div>
                        <p className="font-medium">Property #{row.propId}</p>
                        <p className="text-xs text-muted-foreground">
                          {row.balance.toString()} fractions &middot; Pending yield: {row.pendingYield.toString()}
                        </p>
                      </div>
                      {row.pendingYield > BigInt(0) && (
                        <Button size="sm" onClick={() => handleClaim(row.propId)}>
                          Claim Yield
                        </Button>
                      )}
                    </div>
                  ))}
                </div>
              )}
            </CardContent>
          </Card>
        </TabsContent>

        <TabsContent value="yield" className="space-y-4">
          <Card>
            <CardHeader>
              <CardTitle>Yield History</CardTitle>
            </CardHeader>
            <CardContent>
              <p className="text-sm text-muted-foreground">
                Rent distribution history will appear here.
              </p>
            </CardContent>
          </Card>
        </TabsContent>

        <TabsContent value="loans" className="space-y-4">
          <Card>
            <CardHeader>
              <CardTitle>Loans</CardTitle>
            </CardHeader>
            <CardContent>
              <p className="text-sm text-muted-foreground">
                {summary.activeLoans > 0
                  ? `You have ${summary.activeLoans} active mortgage loan(s).`
                  : "No active loans. Check your mortgage status here."}
              </p>
            </CardContent>
          </Card>
        </TabsContent>
      </Tabs>
    </div>
  )
}
