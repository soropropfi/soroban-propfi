"use client"

import { useState, useEffect } from "react"
import { Card, CardContent, CardHeader, CardTitle, CardDescription } from "@/components/ui/card"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { useWallet } from "@/components/WalletConnect"
import { getConfiguredPropFiSDK, createFreighterSigner } from "@/lib/propfi"

interface ProposalItem {
  id: number
  description: string
  actionType: number
  forVotes: bigint
  againstVotes: bigint
  quorum: bigint
  executed: boolean
  votingEnd: number
}

const PREVIEW_PROPOSALS: ProposalItem[] = [
  {
    id: 1,
    description: "Reduce MortgagePool max LTV from 70% to 65% for EU residential properties",
    actionType: 1,
    forVotes: BigInt(620),
    againstVotes: BigInt(140),
    quorum: BigInt(500),
    executed: false,
    votingEnd: Math.floor(Date.now() / 1000) + 86400,
  },
  {
    id: 2,
    description: "Add Singapore (SG) jurisdiction compliance rules with 180-day minimum attestation",
    actionType: 3,
    forVotes: BigInt(840),
    againstVotes: BigInt(90),
    quorum: BigInt(500),
    executed: true,
    votingEnd: Math.floor(Date.now() / 1000) - 86400,
  },
]

export default function GovernancePage() {
  const { wallet } = useWallet()
  const [proposals, setProposals] = useState<ProposalItem[]>(PREVIEW_PROPOSALS)
  const [votingPower, setVotingPower] = useState<bigint>(BigInt(0))
  const [quorum, setQuorum] = useState<bigint>(BigInt(500))
  const [description, setDescription] = useState("")
  const [actionType, setActionType] = useState("1")
  const [statusMessage, setStatusMessage] = useState<string | null>(null)
  const [isLive, setIsLive] = useState(false)
  const [mounted, setMounted] = useState(false)

  useEffect(() => {
    setMounted(true)
  }, [])

  useEffect(() => {
    const sdk = getConfiguredPropFiSDK()
    setIsLive(Boolean(sdk?.governance))
    if (!sdk?.governance) return

    ;(async () => {
      try {
        const [count, currentQuorum] = await Promise.all([
          sdk.governance!.proposalCount(),
          sdk.governance!.getQuorum(),
        ])
        setQuorum(currentQuorum)
        if (wallet.connected && wallet.address) {
          const power = await sdk.governance!.votingPower(wallet.address)
          setVotingPower(power)
        }
        const loaded: ProposalItem[] = []
        for (let id = 1; id <= count; id++) {
          const p = await sdk.governance!.getProposal(id)
          loaded.push({
            id,
            description: p.description,
            actionType: p.action_type,
            forVotes: BigInt(p.for_votes),
            againstVotes: BigInt(p.against_votes),
            quorum: BigInt(p.quorum),
            executed: p.executed,
            votingEnd: p.voting_end,
          })
        }
        setProposals(loaded)
      } catch (err) {
        console.error("Failed to fetch governance state:", err)
      }
    })()
  }, [wallet.connected, wallet.address])

  if (!mounted) return null

  const handleVote = async (proposalId: number, support: boolean) => {
    const sdk = getConfiguredPropFiSDK()
    if (!sdk?.governance) {
      setProposals((prev) =>
        prev.map((p) =>
          p.id === proposalId
            ? {
                ...p,
                forVotes: support ? p.forVotes + BigInt(10) : p.forVotes,
                againstVotes: !support ? p.againstVotes + BigInt(10) : p.againstVotes,
              }
            : p
        )
      )
      setStatusMessage(
        `Preview mode: recorded ${support ? "For" : "Against"} vote on Proposal #${proposalId}.`
      )
      return
    }

    try {
      setStatusMessage("Submitting vote via Freighter...")
      const signer = createFreighterSigner()
      const hash = await sdk.governance.vote(wallet.address, proposalId, support, signer)
      setStatusMessage(`Vote submitted! Tx: ${hash.slice(0, 12)}...`)
    } catch (err) {
      setStatusMessage(err instanceof Error ? err.message : "Vote failed")
    }
  }

  const handlePropose = async () => {
    if (!description.trim()) return
    const sdk = getConfiguredPropFiSDK()
    if (!sdk?.governance) {
      const nextId = proposals.length + 1
      setProposals((prev) => [
        {
          id: nextId,
          description: description.trim(),
          actionType: Number(actionType) || 1,
          forVotes: BigInt(0),
          againstVotes: BigInt(0),
          quorum,
          executed: false,
          votingEnd: Math.floor(Date.now() / 1000) + 48 * 3600,
        },
        ...prev,
      ])
      setDescription("")
      setStatusMessage(`Preview mode: created Proposal #${nextId}.`)
      return
    }

    try {
      setStatusMessage("Creating proposal via Freighter...")
      const signer = createFreighterSigner()
      const hash = await sdk.governance.propose(
        Number(actionType) || 1,
        new Uint8Array(),
        description.trim(),
        signer
      )
      setDescription("")
      setStatusMessage(`Proposal created! Tx: ${hash.slice(0, 12)}...`)
    } catch (err) {
      setStatusMessage(err instanceof Error ? err.message : "Proposal creation failed")
    }
  }

  return (
    <div className="space-y-8">
      <div className="flex items-start justify-between gap-4">
        <div>
          <h1 className="text-3xl font-bold">Governance</h1>
          <p className="text-muted-foreground mt-1">
            Vote on protocol proposals with your fraction holdings
          </p>
        </div>
        <Badge variant={isLive ? "success" : "secondary"}>
          {isLive ? "Live Network" : "Preview Mode"}
        </Badge>
      </div>

      <div className="grid gap-4 md:grid-cols-2">
        <Card>
          <CardHeader className="pb-2">
            <CardTitle className="text-sm font-medium">Your Voting Power</CardTitle>
          </CardHeader>
          <CardContent>
            <div className="text-2xl font-bold">{votingPower.toString()}</div>
            <p className="text-xs text-muted-foreground">
              {wallet.connected ? "Aggregate fraction holdings" : "Connect wallet to view"}
            </p>
          </CardContent>
        </Card>
        <Card>
          <CardHeader className="pb-2">
            <CardTitle className="text-sm font-medium">Protocol Quorum</CardTitle>
          </CardHeader>
          <CardContent>
            <div className="text-2xl font-bold">{quorum.toString()}</div>
            <p className="text-xs text-muted-foreground">Minimum votes required to pass</p>
          </CardContent>
        </Card>
      </div>

      {statusMessage && (
        <p className="text-sm text-muted-foreground">{statusMessage}</p>
      )}

      <Card>
        <CardHeader>
          <CardTitle>Create Proposal</CardTitle>
          <CardDescription>Submit a new governance proposal for fraction holders</CardDescription>
        </CardHeader>
        <CardContent className="space-y-4">
          <div className="grid gap-4 md:grid-cols-4">
            <div className="space-y-2">
              <Label htmlFor="actionType">Action Type</Label>
              <Input
                id="actionType"
                type="number"
                min="1"
                value={actionType}
                onChange={(e) => setActionType(e.target.value)}
              />
            </div>
            <div className="space-y-2 md:col-span-3">
              <Label htmlFor="description">Description</Label>
              <Input
                id="description"
                value={description}
                onChange={(e) => setDescription(e.target.value)}
                placeholder="Describe the proposed parameter or contract change..."
              />
            </div>
          </div>
          <Button
            onClick={handlePropose}
            disabled={!wallet.connected || !description.trim()}
          >
            {wallet.connected ? "Submit Proposal" : "Connect Wallet to Propose"}
          </Button>
        </CardContent>
      </Card>

      <div className="space-y-4">
        <h2 className="text-xl font-semibold">Proposals</h2>
        {proposals.map((proposal) => (
          <Card key={proposal.id}>
            <CardHeader>
              <div className="flex items-center justify-between gap-4">
                <CardTitle className="text-lg">
                  Proposal #{proposal.id}
                </CardTitle>
                <Badge variant={proposal.executed ? "success" : "warning"}>
                  {proposal.executed ? "Executed" : "Active"}
                </Badge>
              </div>
              <CardDescription>{proposal.description}</CardDescription>
            </CardHeader>
            <CardContent className="flex flex-wrap items-center justify-between gap-4">
              <div className="flex gap-6 text-sm">
                <span>
                  For: <strong>{proposal.forVotes.toString()}</strong>
                </span>
                <span>
                  Against: <strong>{proposal.againstVotes.toString()}</strong>
                </span>
                <span className="text-muted-foreground">
                  Quorum: {proposal.quorum.toString()}
                </span>
              </div>
              {!proposal.executed && wallet.connected && (
                <div className="flex gap-2">
                  <Button size="sm" onClick={() => handleVote(proposal.id, true)}>
                    Vote For
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() => handleVote(proposal.id, false)}
                  >
                    Vote Against
                  </Button>
                </div>
              )}
            </CardContent>
          </Card>
        ))}
      </div>
    </div>
  )
}
