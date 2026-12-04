package exact.payments

import android.os.Looper
import dev.exact.canvas.Cause
import dev.exact.canvas.ExtensionContext
import dev.exact.canvas.Native
import java.time.Duration
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.util.ReflectionHelpers

/** The payer's name and phone are asked of Google Pay whether or not the call asks for shipping, as Apple Pay asks
 * them (`requiredShippingContactFields`). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [31], manifest = Config.NONE, shadows = [PayerContactTest.Host::class])
class PayerContactTest {
    @Implements(Native::class, isInAndroidSdk = false)
    class Host {
        companion object {
            @JvmStatic @Implementation fun __staticInitializer__() {}
            /** A session that takes the handler call and never answers it. */
            @JvmStatic @Implementation fun invoke(body: String): Int = 1
            @JvmStatic @Implementation fun invoked(id: Int): String? = null
        }
    }

    private class Stop : RuntimeException()

    @After fun tearDown() { PaymentsModule.paymentDataRequest = null }

    /** The request [options] make, as Google's JSON, caught at the hatch before any sheet. */
    private fun requested(options: JSONObject): JSONObject {
        var json: String? = null
        PaymentsModule.paymentDataRequest = { json = it.toJson(); throw Stop() }
        val card = JSONObject().put("type", "CARD").put("parameters", JSONObject()
            .put("allowedAuthMethods", JSONArray().put("PAN_ONLY")).put("allowedCardNetworks", JSONArray().put("VISA")))
        val args = JSONObject()
            .put("methodData", JSONArray().put(JSONObject().put("supportedMethods", "https://google.com/pay")
                .put("data", JSONObject().put("allowedPaymentMethods", JSONArray().put(card)))))
            .put("details", JSONObject().put("total", JSONObject().put("label", "Total")
                .put("amount", JSONObject().put("currency", "USD").put("value", "1.00"))))
            .put("options", options)
            .put("onpaymentauthorized", "authorize")
        val module = PaymentsModule(ExtensionContext(RuntimeEnvironment.getApplication(), "payments"))
        try { module.later("showPaymentRequest", args, null, Cause("app", request = 1)) {} } catch (_: Stop) {}
        return JSONObject(requireNotNull(json))
    }

    @Test fun aPhoneWithoutShippingIsAskedWithTheBillingAddress() {
        val request = requested(JSONObject().put("requestPayerName", true).put("requestPayerPhone", true))
        val parameters = request.getJSONArray("allowedPaymentMethods").getJSONObject(0).getJSONObject("parameters")
        assertTrue("the card's billing address, which carries the name: $request", parameters.optBoolean("billingAddressRequired"))
        assertEquals("the billing address's phone: $request", true,
            parameters.optJSONObject("billingAddressParameters")?.optBoolean("phoneNumberRequired"))
    }

    /** What the handler is given for a card payment with a billing address, and [shipping] if given, on a sheet the call
     * made with [options]. */
    private fun authorizedWithBilling(options: JSONObject, shipping: JSONObject? = null): JSONObject {
        val module = PaymentsModule(ExtensionContext(RuntimeEnvironment.getApplication(), "payments"))
        val answers = ArrayList<JSONObject>()
        val args = JSONObject().put("onpaymentauthorized", "authorize").put("details", JSONObject().put("id", "order-1"))
            .put("options", options)
        val sheet = Class.forName("exact.payments.PaymentsModule\$Sheet").declaredConstructors.single().apply { isAccessible = true }
            .newInstance(7, "order-1", args, { a: JSONObject -> answers += a })
        ReflectionHelpers.setField(module, "sheet", sheet)
        val billing = JSONObject().put("name", "Ada Lovelace").put("phoneNumber", "+1 555 0100").put("countryCode", "US")
        val payment = JSONObject().put("paymentMethodData", JSONObject().put("type", "CARD")
            .put("info", JSONObject().put("cardNetwork", "VISA").put("billingAddress", billing)))
        if (shipping != null) payment.put("shippingAddress", shipping)

        module.authorized(payment) {}
        // The handler never answers: past the budget the send is answered with what the handler was given.
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(26))
        return answers.single()
    }

    @Test fun withoutShippingTheNameAndPhoneAreReadFromTheBillingAddress() {
        val answer = authorizedWithBilling(JSONObject().put("requestPayerName", true).put("requestPayerPhone", true))
        assertEquals("Ada Lovelace", answer.optString("payerName"))
        assertEquals("+1 555 0100", answer.optString("payerPhone"))
    }

    @Test fun aBillingAddressAloneGivesNoPayerNameOrPhone() {
        val answer = authorizedWithBilling(JSONObject().put("requestBillingAddress", true))
        assertTrue("payerName unrequested: $answer", answer.isNull("payerName"))
        assertTrue("payerPhone unrequested: $answer", answer.isNull("payerPhone"))
    }

    @Test fun aShippingAddressAloneGivesNoPayerName() {
        val recipient = JSONObject().put("name", "Grace Hopper").put("countryCode", "US").put("postalCode", "10001")
        val answer = authorizedWithBilling(JSONObject().put("requestShipping", true), recipient)
        assertEquals("Grace Hopper", answer.getJSONObject("shippingAddress").optString("recipient"))
        assertTrue("payerName unrequested: $answer", answer.isNull("payerName"))
    }
}
