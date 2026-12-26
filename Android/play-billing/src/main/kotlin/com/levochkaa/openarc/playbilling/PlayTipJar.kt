package com.levochkaa.openarc.playbilling

import android.app.Activity
import android.content.Context
import com.android.billingclient.api.BillingClient
import com.android.billingclient.api.BillingClient.BillingResponseCode
import com.android.billingclient.api.BillingClient.ProductType
import com.android.billingclient.api.BillingClientStateListener
import com.android.billingclient.api.BillingFlowParams
import com.android.billingclient.api.BillingResult
import com.android.billingclient.api.ConsumeParams
import com.android.billingclient.api.PendingPurchasesParams
import com.android.billingclient.api.ProductDetails
import com.android.billingclient.api.Purchase
import com.android.billingclient.api.QueryProductDetailsParams
import com.android.billingclient.api.QueryPurchasesParams
import com.levochkaa.openarc.data.system.isFromGooglePlay
import com.levochkaa.openarc.data.tips.Tip
import com.levochkaa.openarc.data.tips.TipJar
import com.levochkaa.openarc.data.tips.TipOutcome
import kotlin.coroutines.resume
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine

/** Tips sold by Google Play as one-time products. A copy from elsewhere never asks it. One per process, on the main thread. */
class PlayTipJar(context: Context, private val scope: CoroutineScope) : TipJar {
    private val isEnabled = context.isFromGooglePlay
    private val sold = MutableStateFlow(emptyList<Tip>())
    override val tips = sold.asStateFlow()

    private var products = emptyMap<Tip.Size, ProductDetails>()
    private var refreshing: Job? = null
    private var answer: CompletableDeferred<TipOutcome>? = null

    private val client by lazy(LazyThreadSafetyMode.NONE) {
        BillingClient.newBuilder(context.applicationContext)
            .setListener { result, purchases -> scope.launch { update(result, purchases.orEmpty()) } }
            .enablePendingPurchases(PendingPurchasesParams.newBuilder().enableOneTimeProducts().build())
            .enableAutoServiceReconnection()
            .build()
    }

    /** Call it once, at launch: Google Play is asked once the launch has settled. */
    fun start() {
        if (!isEnabled) return
        scope.launch {
            delay(SETTLING)
            refresh()
        }
    }

    override fun refresh() {
        if (!isEnabled || refreshing?.isActive == true) return
        refreshing = scope.launch {
            if (!connect()) return@launch
            finish(purchases())
            val found = products() ?: return@launch
            products = found.mapNotNull { product -> Tip.Size.entries.find { it.productId == product.productId }?.let { it to product } }.toMap()
            sold.value = Tip.Size.entries.mapNotNull { size ->
                products[size]?.oneTimePurchaseOfferDetails?.let { Tip(size, it.formattedPrice) }
            }
        }
    }

    override suspend fun buy(activity: Activity, tip: Tip): TipOutcome {
        val product = products[tip.size] ?: return TipOutcome.FAILED
        val answer = CompletableDeferred<TipOutcome>().also { answer = it }
        val chosen = BillingFlowParams.ProductDetailsParams.newBuilder().setProductDetails(product).build()
        val result = client.launchBillingFlow(activity, BillingFlowParams.newBuilder().setProductDetailsParamsList(listOf(chosen)).build())
        if (result.responseCode != BillingResponseCode.OK) return outcome(result)
        return answer.await()
    }

    /** Also comes for a tip approved while the app runs, which nobody waits for. */
    private suspend fun update(result: BillingResult, purchases: List<Purchase>) {
        val outcome = when {
            result.responseCode != BillingResponseCode.OK -> outcome(result)
            purchases.any { it.purchaseState == Purchase.PurchaseState.PENDING } -> TipOutcome.PENDING
            else -> TipOutcome.PAID
        }
        answer?.complete(outcome)
        answer = null
        finish(purchases)
    }

    private fun outcome(result: BillingResult) = when (result.responseCode) {
        BillingResponseCode.USER_CANCELED -> TipOutcome.CANCELLED
        else -> {
            // An earlier tip that was never finished stands in the way of the next one.
            if (result.responseCode == BillingResponseCode.ITEM_ALREADY_OWNED) refresh()
            TipOutcome.FAILED
        }
    }

    /** Lets the same tip be given again. Google Play returns the money for one not finished in three days. */
    private suspend fun finish(purchases: List<Purchase>) {
        for (purchase in purchases.filter { it.purchaseState == Purchase.PurchaseState.PURCHASED }) {
            val params = ConsumeParams.newBuilder().setPurchaseToken(purchase.purchaseToken).build()
            suspendCancellableCoroutine { done -> client.consumeAsync(params) { _, _ -> done.resume(Unit) } }
        }
    }

    private suspend fun connect(): Boolean = client.isReady || suspendCancellableCoroutine { done ->
        client.startConnection(object : BillingClientStateListener {
            // Comes again each time the client reconnects by itself.
            override fun onBillingSetupFinished(result: BillingResult) {
                if (done.isActive) done.resume(result.responseCode == BillingResponseCode.OK)
            }

            override fun onBillingServiceDisconnected() = Unit
        })
    }

    private suspend fun purchases(): List<Purchase> = suspendCancellableCoroutine { done ->
        val params = QueryPurchasesParams.newBuilder().setProductType(ProductType.INAPP).build()
        client.queryPurchasesAsync(params) { _, purchases -> done.resume(purchases) }
    }

    /** Null when Google Play did not answer. */
    private suspend fun products(): List<ProductDetails>? = suspendCancellableCoroutine { done ->
        val wanted = Tip.Size.entries.map {
            QueryProductDetailsParams.Product.newBuilder().setProductId(it.productId).setProductType(ProductType.INAPP).build()
        }
        client.queryProductDetailsAsync(QueryProductDetailsParams.newBuilder().setProductList(wanted).build()) { result, found ->
            done.resume(found.productDetailsList.takeIf { result.responseCode == BillingResponseCode.OK })
        }
    }

    private companion object {
        const val SETTLING = 30_000L
    }
}
