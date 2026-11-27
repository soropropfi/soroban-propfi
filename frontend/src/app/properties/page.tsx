"use client"

import { useState, useEffect } from "react"
import { Card, CardContent, CardHeader, CardTitle, CardDescription } from "@/components/ui/card"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { useWallet } from "@/components/WalletConnect"
import {
  PropertyStatus,
  getConfiguredPropFiSDK,
  createFreighterSigner,
} from "@/lib/propfi"

interface PropertyItem {
  id: number
  owner: string
  valuation: bigint
  status: PropertyStatus
  jurisdiction: string
  availableFractions?: bigint
}

const PREVIEW_PROPERTIES: PropertyItem[] = [
  { id: 1, owner: "GBZC...4QZJ", valuation: BigInt(500000), status: PropertyStatus.Active, jurisdiction: "US", availableFractions: BigInt(750) },
  { id: 2, owner: "GBZC...4QZJ", valuation: BigInt(350000), status: PropertyStatus.Active, jurisdiction: "US", availableFractions: BigInt(420) },
  { id: 3, owner: "GBZC...4QZJ", valuation: BigInt(750000), status: PropertyStatus.Active, jurisdiction: "EU", availableFractions: BigInt(1000) },
  { id: 4, owner: "GBZC...4QZJ", valuation: BigInt(200000), status: PropertyStatus.UnderMaintenance, jurisdiction: "SG", availableFractions: BigInt(0) },
]

const statusBadgeVariant: Record<PropertyStatus, "default" | "secondary" | "warning" | "success"> = {
  [PropertyStatus.Active]: "success",
  [PropertyStatus.Inactive]: "secondary",
  [PropertyStatus.UnderMaintenance]: "warning",
}

export default function PropertiesPage() {
  const { wallet } = useWallet()
  const [properties, setProperties] = useState<PropertyItem[]>(PREVIEW_PROPERTIES)
  const [search, setSearch] = useState("")
  const [mounted, setMounted] = useState(false)
  const [isLive, setIsLive] = useState(false)
  const [loading, setLoading] = useState(false)
  const [selectedPropId, setSelectedPropId] = useState<number | null>(null)
  const [buyAmount, setBuyAmount] = useState("10")
  const [txStatus, setTxStatus] = useState<string | null>(null)

  useEffect(() => {
    setMounted(true)
    const sdk = getConfiguredPropFiSDK()
    if (!sdk) return

    setIsLive(true)
    setLoading(true)
    ;(async () => {
      try {
        const count = await sdk.propertyRegistry.propertyCount()
        const items: PropertyItem[] = []
        for (let id = 1; id <= count; id++) {
          const [prop, jurisdiction] = await Promise.all([
            sdk.propertyRegistry.getProperty(id),
            sdk.propertyRegistry.getPropertyJurisdiction(id),
          ])
          let available: bigint | undefined
          try {
            available = await sdk.fractionVault.availableFractions(id)
          } catch {
            available = undefined
          }
          items.push({
            id,
            owner: prop.owner,
            valuation: BigInt(prop.valuation),
            status: prop.status,
            jurisdiction,
            availableFractions: available,
          })
        }
        setProperties(items)
      } catch (err) {
        console.error("Failed to fetch properties:", err)
      } finally {
        setLoading(false)
      }
    })()
  }, [])

  if (!mounted) return null

  const filtered = properties.filter(
    (p) =>
      p.jurisdiction.toLowerCase().includes(search.toLowerCase()) ||
      p.id.toString().includes(search)
  )

  const formatValuation = (val: bigint): string => {
    const num = Number(val)
    if (num >= 1_000_000) return `$${(num / 1_000_000).toFixed(1)}M`
    if (num >= 1_000) return `$${(num / 1_000).toFixed(0)}K`
    return `$${num}`
  }

  const handleBuy = async (propId: number) => {
    const amount = BigInt(buyAmount || "0")
    if (amount <= BigInt(0)) {
      setTxStatus("Enter a positive fraction amount.")
      return
    }

    const sdk = getConfiguredPropFiSDK()
    if (!sdk) {
      setTxStatus(`Preview mode: simulated purchase of ${amount.toString()} fractions for Property #${propId}.`)
      setSelectedPropId(null)
      return
    }

    try {
      setTxStatus("Submitting transaction to Freighter...")
      const signer = createFreighterSigner()
      const hash = await sdk.fractionVault.buyFraction(
        wallet.address,
        propId,
        amount,
        signer
      )
      setTxStatus(`Purchase submitted! Tx: ${hash.slice(0, 12)}...`)
      setSelectedPropId(null)
    } catch (err) {
      setTxStatus(err instanceof Error ? err.message : "Transaction failed")
    }
  }

  return (
    <div className="space-y-8">
      <div className="flex items-start justify-between gap-4">
        <div>
          <h1 className="text-3xl font-bold">Properties</h1>
          <p className="text-muted-foreground mt-1">
            Browse tokenized real estate properties
          </p>
        </div>
        <Badge variant={isLive ? "success" : "secondary"}>
          {isLive ? "Live Network" : "Preview Mode"}
        </Badge>
      </div>

      <div className="flex flex-wrap items-center gap-4">
        <Input
          placeholder="Search by jurisdiction or ID..."
          value={search}
          onChange={(e) => setSearch(e.target.value)}
          className="max-w-sm"
        />
        {txStatus && (
          <p className="text-sm text-muted-foreground">{txStatus}</p>
        )}
      </div>

      {loading ? (
        <Card>
          <CardContent className="p-6 text-center text-muted-foreground">
            Loading properties from Soroban...
          </CardContent>
        </Card>
      ) : (
        <div className="grid gap-6 md:grid-cols-2 lg:grid-cols-3">
          {filtered.length === 0 ? (
            <Card className="col-span-full">
              <CardContent className="p-6 text-center text-muted-foreground">
                No properties found.
              </CardContent>
            </Card>
          ) : (
            filtered.map((property) => (
              <Card key={property.id} className="overflow-hidden">
                <div className="h-2 bg-primary" />
                <CardHeader>
                  <div className="flex items-center justify-between">
                    <CardTitle className="text-lg">Property #{property.id}</CardTitle>
                    <Badge variant={statusBadgeVariant[property.status]}>
                      {property.status}
                    </Badge>
                  </div>
                  <CardDescription>Jurisdiction: {property.jurisdiction}</CardDescription>
                </CardHeader>
                <CardContent className="space-y-3">
                  <div className="flex justify-between text-sm">
                    <span className="text-muted-foreground">Valuation</span>
                    <span className="font-medium">{formatValuation(property.valuation)}</span>
                  </div>
                  {property.availableFractions !== undefined && (
                    <div className="flex justify-between text-sm">
                      <span className="text-muted-foreground">Available Fractions</span>
                      <span className="font-medium">{property.availableFractions.toString()}</span>
                    </div>
                  )}
                  <div className="flex justify-between text-sm">
                    <span className="text-muted-foreground">Owner</span>
                    <span className="font-mono text-xs">
                      {property.owner.length > 14
                        ? `${property.owner.slice(0, 6)}...${property.owner.slice(-4)}`
                        : property.owner}
                    </span>
                  </div>
                  {wallet.connected && property.status === PropertyStatus.Active && (
                    <div className="pt-2 space-y-2">
                      {selectedPropId === property.id ? (
                        <div className="flex gap-2">
                          <Input
                            type="number"
                            min="1"
                            value={buyAmount}
                            onChange={(e) => setBuyAmount(e.target.value)}
                            className="h-9"
                            aria-label="Fraction amount"
                          />
                          <Button size="sm" onClick={() => handleBuy(property.id)}>
                            Confirm
                          </Button>
                          <Button
                            size="sm"
                            variant="outline"
                            onClick={() => setSelectedPropId(null)}
                          >
                            Cancel
                          </Button>
                        </div>
                      ) : (
                        <Button
                          size="sm"
                          className="w-full"
                          onClick={() => setSelectedPropId(property.id)}
                        >
                          Buy Fractions
                        </Button>
                      )}
                    </div>
                  )}
                </CardContent>
              </Card>
            ))
          )}
        </div>
      )}
    </div>
  )
}
